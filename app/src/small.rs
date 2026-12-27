//! Small windows: Get Info, copying, replacing, Force Quit, About. The page is small.html, its kinds are ui/small/<what>.js.
//! Each is made for one thing and gone when it is closed. How they look to Windows is in windows_ui.rs, with that of our other windows.
use crate::{commands::run, state::{self, lock, AppState}, windows_ui::{self, px}};
use serde_json::{json, Value};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use vt_win::Rect;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SWP_SHOWWINDOW, WINDOWPOS, WM_CLOSE, WM_WINDOWPOSCHANGING};

const PREFIX: &str = "small-";
const MOST: usize = 12;
/// Css px: the first Get Info window from the upper left corner of the free room, and the air between two of them.
const FROM: (f64, f64) = (20.0, 16.0);
const AIR: f64 = 12.0;
/// A new row of them begins so much lower and further right.
const STEP: f64 = 28.0;

/// `size`: css px, from its page. `set`: it has its place, from now on it only grows and shrinks there.
#[derive(Debug, PartialEq)]
struct Small { n: u32, what: String, arg: Value, size: Option<(f64, f64)>, set: bool }
static ALL: Mutex<Vec<Small>> = Mutex::new(Vec::new());

/// "small-info-1", "small-about-2": what it is, and a number that never comes twice.
pub fn is_small(label: &str) -> bool { number(label).is_some() }
fn number(label: &str) -> Option<u32> { label.strip_prefix(PREFIX)?.rsplit('-').next()?.parse().ok() }
fn label(what: &str, n: u32) -> String { format!("{PREFIX}{what}-{n}") }
/// "info", "about": the kind that stands in a label. mission.rs tells by it whose window it is.
pub fn what(label: &str) -> Option<&str> { number(label)?; Some(label.strip_prefix(PREFIX)?.rsplit_once('-')?.0) }

/// Its name for Windows, and its size until the page says how high it is.
fn kind(what: &str) -> Option<(&'static str, f64, f64)> {
    Some(match what {
        "info" => ("Get Info", 302.0, 560.0),
        "copy" => ("Copy", 404.0, 88.0),
        "replace" => ("Replace", 404.0, 120.0),
        "force" => ("Force Quit Applications", 368.0, 308.0),
        "about" => ("About This PC", 280.0, 487.0),
        _ => return None,
    })
}
/// For `windows_ui::create`.
pub fn shape(label: &str) -> (&'static str, f64, f64) {
    let all = lock(&ALL);
    all.iter().find(|s| Some(s.n) == number(label)).and_then(|s| kind(&s.what)).unwrap_or(("Mac_into_pc", 300.0, 200.0))
}

#[derive(Debug, PartialEq)]
enum Asked { There(u32), New(u32) }
fn asked(all: &mut Vec<Small>, next: &mut u32, what: &str, arg: Value) -> Result<Asked, String> {
    if let Some(s) = all.iter().find(|s| s.what == what && s.arg == arg) { return Ok(Asked::There(s.n)); }
    if all.len() >= MOST { return Err("Too many small windows are open. Close one and try again.".into()); }
    *next += 1;
    all.push(Small { n: *next, what: what.into(), arg, size: None, set: false });
    Ok(Asked::New(*next))
}
/// The list is free again when this is done. It has to be: showing or making a window waits for the main thread, and that one may be
/// waiting for the list, in `small_start` or `closed`. Written into the head of a `match`, the lock would last until its end.
fn look_up(next: &mut u32, what: &str, arg: Value) -> Result<Asked, String> { asked(&mut lock(&ALL), next, what, arg) }

// ---------- places, all physical ----------
/// Get Info windows stand side by side, a full row begins again a bit lower. A place counts as taken when one begins there.
fn beside(area: Rect, k: f64, (w, h): (i32, i32), others: &[Rect]) -> Rect {
    let (left, top, step) = (area.x + px(FROM.0, k), area.y + px(FROM.1, k), px(STEP, k));
    let row = ((area.x + area.w - left) / (w + px(AIR, k))).max(1);
    let place = |n: i32| (left + n % row * (w + px(AIR, k)) + n / row * step, top + n / row * step);
    let taken = |(x, y): (i32, i32)| others.iter().any(|o| (o.x - x).abs() < step / 2 && (o.y - y).abs() < step / 2);
    let free = (0..=MOST as i32).map(place).find(|p| !taken(*p)).unwrap_or((left, top));
    kept(area, free, (w, h))
}
/// With this upper left corner, or as near to it as the screen allows.
fn kept(area: Rect, (x, y): (i32, i32), (w, h): (i32, i32)) -> Rect {
    let (w, h) = (w.min(area.w), h.min(area.h));
    Rect { x: x.min(area.x + area.w - w).max(area.x), y: y.min(area.y + area.h - h).max(area.y), w, h }
}

// ---------- opening ----------
/// Opens one, or brings the one with the same `what` and `arg` to the front. From a worker thread.
pub fn open(app: &AppHandle, what: &str, arg: Value) -> Result<(), String> {
    static OPENING: Mutex<u32> = Mutex::new(0);
    if kind(what).is_none() { return Err("There is no such window.".into()); }
    let mut next = lock(&OPENING); // two quick clicks open one window
    let there = |what: &str, n| app.get_webview_window(&label(what, n));
    let mut gone: Vec<(String, u32)> = lock(&ALL).iter().map(|s| (s.what.clone(), s.n)).collect();
    gone.retain(|(what, n)| there(what, *n).is_none()); // without a word: it does not count
    lock(&ALL).retain(|s| !gone.iter().any(|(_, n)| *n == s.n));
    let n = match look_up(&mut next, what, arg)? {
        Asked::There(n) => return there(what, n).map_or(Ok(()), |w| windows_ui::come_up(&w).map_err(failed)),
        Asked::New(n) => n,
    };
    let done = windows_ui::create(app, &label(what, n)).map_err(|e| e.to_string()).and_then(|w| {
        fit(app, &w);
        windows_ui::unseen_until_drawn(&w);
        if what != "copy" { return windows_ui::come_up(&w); }
        // Copying goes on behind other work: its window comes without taking the keyboard away from that.
        let (tx, rx) = std::sync::mpsc::channel();
        let own = w.clone();
        w.run_on_main_thread(move || {
            let quiet = windows_ui::hwnd(&own).is_some_and(|h| unsafe { SetWindowSubclass(h, Some(quiet_proc), 1, n as usize) }.as_bool());
            if !quiet { state::log("the window for copying could not be set up"); }
            let _ = tx.send(());
        }).map_err(|e| e.to_string())?;
        let _ = rx.recv_timeout(std::time::Duration::from_secs(1));
        w.show().map_err(|e| e.to_string())
    });
    if done.is_err() {
        match there(what, n) { Some(w) => { let _ = w.close(); } None => closed(&label(what, n)) }
    }
    done.map_err(failed)
}
fn failed(e: String) -> String { state::plain(e, "That window did not open. Try again.") }

/// It takes the keyboard when it is clicked, but not by being shown. Alt+F4, or "Close" in the dock while it is away: its page hides it, as with
/// the red button, for the work goes on and must be found again. The app itself closes its windows without this message.
unsafe extern "system" fn quiet_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, n: usize) -> LRESULT {
    if msg == WM_CLOSE {
        if let Some(app) = crate::commands::APP.get() { let _ = app.emit_to(label("copy", n as u32).as_str(), "copy-close", ()); }
        return LRESULT(0);
    }
    if msg == WM_WINDOWPOSCHANGING && lp.0 != 0 {
        let p = &mut *(lp.0 as *mut WINDOWPOS);
        if p.flags.contains(SWP_SHOWWINDOW) { p.flags |= SWP_NOACTIVATE; }
    }
    DefSubclassProc(h, msg, wp, lp)
}

/// Gives a window the size its page has asked for, and the first time its place. Never from the thread of the windows: it waits for that one.
fn fit(app: &AppHandle, w: &WebviewWindow) {
    static FITTING: Mutex<()> = Mutex::new(());
    let _one = lock(&FITTING);
    let Some((n, h)) = number(w.label()).zip(windows_ui::hwnd(w)) else { return };
    let (what, size, set, infos) = {
        let mut all = lock(&ALL);
        let infos: Vec<u32> = all.iter().filter(|s| s.what == "info" && s.n != n).map(|s| s.n).collect();
        let Some(s) = all.iter_mut().find(|s| s.n == n) else { return };
        let set = std::mem::replace(&mut s.set, s.size.is_some());
        (s.what.clone(), s.size.or_else(|| kind(&s.what).map(|k| (k.1, k.2))), set, infos)
    };
    let (Some(now), Some((css_w, css_h))) = (windows_ui::client(h), size) else { return };
    let to = if set {
        let Some((_, free, k)) = windows_ui::screen_of(h) else { return };
        let size = (px(css_w, k), px(css_h, k));
        if size == (now.w, now.h) { return; } // also when the user has moved it half out of the screen
        kept(free, (now.x, now.y), size)
    } else {
        let st = app.state::<AppState>();
        let (free, k) = (windows_ui::work_area(&st), lock(&st.monitor).1);
        let size = (px(css_w, k), px(css_h, k));
        if what == "info" {
            let others: Vec<Rect> = infos.into_iter().filter_map(|n| windows_ui::client(windows_ui::hwnd(&app.get_webview_window(&label("info", n))?)?)).collect();
            beside(free, k, size, &others)
        } else { windows_ui::centred(free, size.0, size.1) }
    };
    if to != now { windows_ui::place(w, to); }
}

/// It is gone.
pub fn closed(label: &str) { lock(&ALL).retain(|s| Some(s.n) != number(label)); }

// ---------- for the pages ----------
#[tauri::command]
pub async fn small_open(app: AppHandle, what: String, arg: Value) -> Result<(), String> { run(move || open(&app, &what, arg)).await }
/// { what, arg } of the window that asks.
#[tauri::command]
pub fn small_start(window: WebviewWindow) -> Result<Value, String> {
    let all = lock(&ALL);
    let mine = all.iter().find(|s| Some(s.n) == number(window.label())).ok_or("This window is not known.")?;
    Ok(json!({ "what": mine.what, "arg": mine.arg }))
}
/// Css px, whenever the page changes its height.
#[tauri::command]
pub async fn small_size(app: AppHandle, window: WebviewWindow, w: f64, h: f64) -> Result<(), String> {
    if !(w.is_finite() && h.is_finite() && w >= 1.0 && h >= 1.0) { return Err("That is not a size.".into()); }
    match lock(&ALL).iter_mut().find(|s| Some(s.n) == number(window.label())) {
        Some(s) => s.size = Some((w.min(4000.0), h.min(4000.0))),
        None => return Err("This window does not change its size.".into()),
    }
    run(move || { fit(&app, &window); Ok(()) }).await
}
#[tauri::command]
pub fn small_close(window: WebviewWindow) { if is_small(window.label()) { let _ = window.close(); } }

#[cfg(test)]
mod tests {
    use super::*;
    const WORK: Rect = Rect { x: 0, y: 34, w: 1440, h: 780 };

    #[test]
    fn the_same_thing_opens_one_window_and_there_are_twelve_at_most() {
        let (mut all, mut next) = (Vec::new(), 0);
        let mut ask = |all: &mut Vec<Small>, what: &str, arg: Value| asked(all, &mut next, what, arg);
        assert_eq!(ask(&mut all, "about", Value::Null), Ok(Asked::New(1)));
        assert_eq!(ask(&mut all, "about", Value::Null), Ok(Asked::There(1)));
        assert_eq!(ask(&mut all, "info", json!({ "paths": ["C:\\a.txt"] })), Ok(Asked::New(2)));
        assert_eq!(ask(&mut all, "info", json!({ "paths": ["C:\\b.txt"] })), Ok(Asked::New(3)), "another file");
        assert_eq!(ask(&mut all, "info", json!({ "paths": ["C:\\a.txt"] })), Ok(Asked::There(2)));
        for n in 4..=MOST as u32 { assert_eq!(ask(&mut all, "copy", json!({ "job": n })), Ok(Asked::New(n))); }
        let no = ask(&mut all, "force", Value::Null).unwrap_err();
        assert!(no.len() < 90 && no.ends_with('.') && all.len() == MOST);
        assert_eq!(ask(&mut all, "about", Value::Null), Ok(Asked::There(1)), "one that is there can always be shown");
        all.retain(|s| s.n != 5);
        assert_eq!(ask(&mut all, "force", Value::Null), Ok(Asked::New(13)), "a number is never used twice");
    }

    /// The main thread asks for the list while a window comes up. Before, it waited for ever.
    #[test]
    fn the_list_is_free_while_a_window_comes_up() {
        let free = || std::thread::spawn(|| ALL.try_lock().is_ok()).join().unwrap();
        let mut next = 0;
        for there in [false, true] {
            match look_up(&mut next, "about", Value::Null) {
                Ok(Asked::There(1)) if there => assert!(free()),
                Ok(Asked::New(1)) if !there => assert!(free()),
                other => panic!("{other:?}"),
            }
        }
        closed("small-about-1");
        assert!(lock(&ALL).is_empty());
    }

    #[test]
    fn which_windows_are_small_ones() {
        for k in ["info", "copy", "replace", "force", "about"] { assert_eq!((number(&label(k, 12)), what(&label(k, 12))), (Some(12), Some(k))); }
        for l in ["small-1", "small-info", "small-", "finder-1"] { assert_eq!(what(l), None, "{l}"); }
        for (l, is) in [("small-1", true), ("small-info-12", true), ("small-", false), ("small-info", false), ("finder-1", false), ("settings", false)] { assert_eq!(is_small(l), is, "{l}"); }
        for what in ["info", "copy", "replace", "force", "about"] { assert!(kind(what).is_some_and(|(name, w, h)| !name.is_empty() && w >= 280.0 && h > 0.0), "{what}"); }
        // It opens as large as its page is, so nothing jumps.
        assert_eq!(kind("replace"), Some(("Replace", 404.0, 120.0)));
        assert!(include_str!("../../ui/small/replace.js").contains("width = 404"));
        assert_eq!(kind("force"), Some(("Force Quit Applications", 368.0, 308.0)));
        assert!(include_str!("../../ui/small/force.js").contains("width = 368"));
        assert!(kind("other").is_none());
    }

    #[test]
    fn info_windows_stand_side_by_side_and_then_in_a_lower_row() {
        for k in [1.0, 1.25, 1.5, 2.0] {
            let area = Rect { x: px(WORK.x as f64, k), y: px(WORK.y as f64, k), w: px(WORK.w as f64, k), h: px(WORK.h as f64, k) };
            let size = (px(302.0, k), px(560.0, k));
            let mut all: Vec<Rect> = Vec::new();
            for _ in 0..MOST {
                let r = beside(area, k, size, &all);
                assert!(r.x >= area.x && r.y >= area.y && r.x + r.w <= area.x + area.w && r.y + r.h <= area.y + area.h, "{r:?} at {k}");
                assert!(all.iter().all(|o| (o.x, o.y) != (r.x, r.y)), "{r:?} at {k}");
                all.push(r);
            }
            assert_eq!((all[0].x, all[0].y), (px(20.0, k), area.y + px(16.0, k)));
            assert!((1..4).all(|n| all[n].y == all[0].y && all[n].x == all[n - 1].x + size.0 + px(12.0, k)), "four in a row at {k}");
            assert!(all[4].y == all[0].y + px(28.0, k) && all[4].x == all[0].x + px(28.0, k));
            // The second is closed: the next one takes its place.
            let second = all.remove(1);
            assert_eq!(beside(area, k, size, &all), second);
        }
        let tight = beside(Rect { x: 0, y: 0, w: 280, h: 300 }, 1.0, (302, 560), &[]);
        assert_eq!(tight, Rect { x: 0, y: 0, w: 280, h: 300 }, "never larger than the screen");
    }

    #[test]
    fn a_window_that_grows_stays_where_it_is_as_far_as_the_screen_allows() {
        assert_eq!(kept(WORK, (500, 200), (302, 400)), Rect { x: 500, y: 200, w: 302, h: 400 });
        assert_eq!(kept(WORK, (500, 500), (302, 400)), Rect { x: 500, y: 414, w: 302, h: 400 }, "up, not under the taskbar");
        assert_eq!(kept(WORK, (1300, 10), (302, 400)), Rect { x: 1138, y: 34, w: 302, h: 400 });
        assert_eq!(kept(WORK, (500, 200), (302, 2000)), Rect { x: 500, y: 34, w: 302, h: 780 });
        let second = Rect { x: -1920, y: -200, w: 1920, h: 1040 };
        assert_eq!(kept(second, (-2000, 700), (420, 180)), Rect { x: -1920, y: 660, w: 420, h: 180 });
    }
}
