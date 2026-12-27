//! Glass behind the windows of Windows itself while the setting `glassy` is on. The work is in vt_win::glassy.
use crate::lights::Switch;
use crate::state::{self, lock, log, AppState};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};
use vt_win::glassy::Glassy;

static GLASSY: Mutex<Switch<Glassy>> = Mutex::new(Switch::new());

/// Never in a safe run: there nothing on the desktop may change.
pub fn start(app: &AppHandle) {
    if app.state::<AppState>().safe { return; }
    let handle = app.clone();
    crate::native::hear(app, "settings-changed", move |_| later(&handle, false));
    later(app, true);
}

/// Not on the thread that tells. The setting is read under the lock, so the last change wins.
fn later(app: &AppHandle, first: bool) {
    let app = app.clone();
    crate::background::aside(move || {
        let mut glassy = lock(&GLASSY);
        if first && !glassy.closed() { vt_win::glassy::restore_all(); } // what a run that ended badly left behind
        let wanted = lock(&app.state::<AppState>().settings).glassy;
        // The glass outlives a crash of ours, so the helper that takes it off must be there first.
        let start = || if state::helper(&app) { vt_win::glassy::start() } else { Err("Windows keep their solid ground: the safety helper did not start.".into()) };
        match glassy.set(wanted, start) { Ok(()) => crate::settings::runs(&app, &["glassy"]), Err(e) => { log(&e); crate::settings::refused(&app, &["glassy"], e); } }
        vt_win::glassy::look_again(); // `frames` may have been switched just now, and it writes the colour of title bars too
    });
}

/// After `frames`, which gives title bars back in its own way: for Explorer the last word must be ours.
pub fn stop() {
    crate::frames::stop();
    lock(&GLASSY).close();
}
