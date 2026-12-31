//! Threads that keep the pages up to date: status, windows, look, search index.
use crate::{look, state::{self, lock, AppState}, windows_ui};
use std::{sync::{atomic::Ordering::SeqCst, mpsc::{channel, RecvTimeoutError, Sender}}, time::{Duration, Instant}};
use tauri::{AppHandle, Emitter, Manager};
use vt_win::{watch::WinEvent, WindowInfo};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MonitorFromWindow, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow};

/// A panic in one of the libraries costs one turn of a loop, not the loop.
pub fn guard<T>(f: impl FnOnce() -> T) -> Option<T> { std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok() }

/// A thread of its own for something that nobody waits for. `std::thread::spawn` panics when Windows gives no thread, and that would hit whoever
/// asked, with all the locks it holds: here it is said in the log, and only this work is not done. True: it is on its way.
pub fn aside<T>(f: impl FnOnce() -> T + Send + 'static) -> bool { begun(std::thread::Builder::new().spawn(move || { guard(f); })) }
fn begun<T>(made: std::io::Result<T>) -> bool {
    if let Err(e) = &made { state::log(&format!("Windows gives no thread, so something was not done: {e}")); }
    made.is_ok()
}

fn every(period: Duration, app: &AppHandle, mut f: impl FnMut(&AppHandle, u64) + Send + 'static) {
    let app = app.clone();
    aside(move || {
        let mut n = 0;
        loop {
            guard(|| f(&app, n));
            n += 1;
            std::thread::sleep(period);
        }
    });
}

pub fn start(app: &AppHandle) {
    let _ = crate::commands::APP.set(app.clone());
    every(Duration::from_secs(2), app, |app, _| { status(app); crate::dnd::look(app); });
    every(Duration::from_secs(2), app, |app, n| {
        screen(app);
        if n % 5 == 0 { look::refresh_wallpaper(app); } // every 10 s
    });
    // The first list of windows is slow: not when the dock first asks for it.
    aside(vt_win::list_windows);
    // The search index: now, every 10 minutes, and soon after something lands in Downloads.
    let downloads = crate::dock::known_folder(&windows::Win32::UI::Shell::FOLDERID_Downloads);
    let changed = move || downloads.as_ref().and_then(|d| std::fs::metadata(d).and_then(|m| m.modified()).ok());
    let (mut seen, mut online) = (None, false);
    every(Duration::from_secs(30), app, move |app, n| {
        let (now, may) = (changed(), crate::settings::started(app)); // the exchange rates come from the internet: only after Start
        if n % 20 == 0 || now != seen || may != online { app.state::<AppState>().engine.refresh(may); }
        (seen, online) = (now, may);
    });
    every(Duration::from_secs(15), app, |app, _| {
        windows_ui::put_away(app);
        crate::native::browser::look(app);
        crate::light::look(app);
    });
    // The recycle bin: Windows sends no event that says it is full or empty.
    let mut held = None;
    every(Duration::from_secs(8), app, move |app, _| {
        if !lock(&app.state::<AppState>().settings).dock_bin { return held = None; }
        let now = Some(crate::peek::bin());
        if now != held { let _ = app.emit("bin-changed", now); }
        held = now;
    });
    let app = app.clone();
    aside(move || watch(&app));
}

fn status(app: &AppHandle) {
    let st = app.state::<AppState>();
    let turn = st.status_turn.load(SeqCst);
    let now = vt_system::status();
    if st.status_turn.load(SeqCst) != turn { return; } // the user changed something meanwhile: this is old news
    // Search offers the other direction: "Turn dark mode off" while it is on.
    st.engine.set_state(vt_search::State {
        dark: Some(now.dark_mode),
        awake: Some(now.keep_awake),
        muted: now.volume.as_ref().map(|v| v.muted),
        wifi: now.wifi.available.then_some(now.wifi.on),
        bluetooth: now.bluetooth.available.then_some(now.bluetooth.on),
    });
    let changed = {
        let mut known = lock(&st.status);
        let changed = known.as_ref() != Some(&now);
        *known = Some(now.clone());
        changed
    };
    if changed { let _ = app.emit("status-changed", &now); }
}

/// Monitor, scale and dark mode.
fn screen(app: &AppHandle) {
    let st = app.state::<AppState>();
    let now = vt_win::primary_monitor();
    let moved = std::mem::replace(&mut *lock(&st.monitor), now) != now;
    if moved {
        windows_ui::place_bars(app);
        state::apply_again(app);
    }
    let dark = vt_system::display::dark_mode();
    let was_dark = std::mem::replace(&mut lock(&st.look).dark, dark);
    look::change(app, |l| l.scale = now.1);
    if was_dark != dark {
        let look = lock(&st.look).clone();
        let _ = app.emit("look-changed", &look);
        windows_ui::dress(app); // the edges of the windows are light or dark too
    }
}

fn watch(app: &AppHandle) {
    let (tx, mut rx) = channel();
    let of = app.clone();
    vt_win::opened::only(move |w| crate::large::wants(&of, w));
    let listen = |tx: Sender<WinEvent>| match guard(|| vt_win::watch::start(move |e| { let _ = tx.send(e); })) {
        Some(Ok(w)) => Some(w),
        Some(Err(e)) => {
            state::log(&format!("windows are not watched: {e}"));
            None
        }
        None => None,
    };
    // Before the button Start of the welcome nothing of ours listens to other programs: until then the list is only read again.
    let waits = || { let st = app.state::<AppState>(); !st.safe && !lock(&st.settings).welcomed };
    let (mut tx, mut _watcher, mut seen) = (Some(tx), None, Vec::new());
    // After a change, look once more a moment later: maximizing and title colours take a while to settle.
    let mut again = false;
    let mut own = Vec::new();
    let mut later: Option<Instant> = None;
    loop {
        if tx.is_some() && !waits() && later.is_none_or(|t| t <= Instant::now()) {
            _watcher = tx.take().and_then(listen);
            // It did not start: the list is read again and again as before, and in half a minute it is tried once more.
            if _watcher.is_none() {
                let (new_tx, new_rx) = channel();
                (tx, rx, later) = (Some(new_tx), new_rx, Some(Instant::now() + Duration::from_secs(30)));
            }
        }
        vt_win::opened::set(opens_large(app));
        let wait = Duration::from_millis(if again { 350 } else { 1500 });
        let event = match rx.recv_timeout(wait) {
            Ok(e) => Some(e),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => {
                std::thread::sleep(wait);
                None
            }
        };
        // The watcher hears nothing of our own windows: a Finder window that opened, closed or was minimized is seen here.
        let mine = guard(vt_win::own_windows).unwrap_or_default();
        let ours = std::mem::replace(&mut own, mine) != own;
        let read = tx.is_some() && {
            let now = guard(vt_win::list_windows).unwrap_or_default();
            let changed = now != seen;
            seen = now;
            changed
        };
        if ours || read || event == Some(WinEvent::List) { let _ = app.emit("windows-changed", ()); }
        guard(|| front(app));
        if event == Some(WinEvent::Foreground) {
            guard(|| windows_ui::close_left_behind(app));
            guard(|| crate::shots::close_left_behind(app));
        }
        again = event.is_some();
    }
}

/// Whether some apps open in full size: not before Start, and nothing of the kind in safe mode.
fn opens_large(app: &AppHandle) -> bool {
    let st = app.state::<AppState>();
    let s = lock(&st.settings);
    !st.safe && s.welcomed && s.open_large
}

/// The window in front is on the primary monitor, where the bars are.
pub fn front_on_primary() -> bool {
    let fg = unsafe { GetForegroundWindow() };
    !fg.is_invalid() && on_primary(fg.0 as i64)
}

/// Keep the new front window. True only when something about it changed.
fn update(known: &mut Option<WindowInfo>, now: &Option<WindowInfo>) -> bool {
    if known == now { return false; }
    known.clone_from(now);
    true
}

fn on_primary(hwnd: i64) -> bool {
    unsafe { MonitorFromWindow(HWND(hwnd as _), MONITOR_DEFAULTTONEAREST) == MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) }
}

fn is_desktop(h: HWND) -> bool {
    let mut buf = [0u16; 32];
    let n = unsafe { GetClassNameW(h, &mut buf) }.max(0) as usize;
    matches!(String::from_utf16_lossy(&buf[..n]).as_str(), "Progman" | "WorkerW")
}

/// The app in front, for the menu bar and the dock. Our Finder and the settings are apps like any other. Our bars and popups
/// and shell surfaces (Start, the taskbar) do not count: while one of them has the focus, the last app stays "in front". Only the desktop itself means nothing is.
fn front(app: &AppHandle) {
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() { return; } // between two windows
    let now = vt_win::foreground();
    let ours = || windows_ui::is_desktop(app, fg); // our own icons
    if now.is_none() && !is_desktop(fg) && !ours() { return; }
    let st = app.state::<AppState>();
    st.maximized.store(now.as_ref().is_some_and(|w| w.maximized && on_primary(w.hwnd)), SeqCst);
    let changed = update(&mut lock(&st.front), &now);
    if changed { let _ = app.emit("front-changed", &now); }
    crate::widgets_more::front(app, now.as_ref(), changed);
    let color = vt_win::maximized_color();
    look::change(app, |l| l.bar_color = color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_thread_and_a_panic_cost_only_the_work() {
        let (tx, rx) = channel();
        assert!(aside(move || { let _ = tx.send(7); panic!("a test") }));
        assert_eq!(rx.recv(), Ok(7));
        assert!(!begun::<()>(Err(std::io::Error::from_raw_os_error(1455))), "the paging file is too small");
    }

    #[test]
    fn front_changed_only_when_a_field_changed() {
        let w = WindowInfo { hwnd: 7, title: "Notes".into(), exe: "a.exe".into(), aumid: String::new(), app_name: "A".into(), target: "a.exe".into(), minimized: false, maximized: false, focused: true };
        let mut known = None;
        assert!(update(&mut known, &Some(w.clone())));
        assert!(!update(&mut known, &Some(w.clone())), "the same window, nothing new");
        assert!(update(&mut known, &Some(WindowInfo { title: "Notes 2".into(), ..w.clone() })), "a new title");
        assert!(update(&mut known, &Some(WindowInfo { maximized: true, title: "Notes 2".into(), ..w })));
        assert!(update(&mut known, &None) && !update(&mut known, &None), "the desktop, once");
    }
}
