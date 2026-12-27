//! The Mac look for all app windows while the setting `frames` is on. The work is in vt_win::frames.
use crate::lights::Switch;
use crate::state::{self, lock, log, AppState};
use std::{sync::Mutex, time::Duration};
use tauri::{AppHandle, Manager};
use vt_win::frames::Frames;

static FRAMES: Mutex<Switch<Frames>> = Mutex::new(Switch::new());

/// Never in a safe run: there nothing on the desktop may change.
pub fn start(app: &AppHandle) {
    if app.state::<AppState>().safe { return; }
    let handle = app.clone();
    crate::native::hear(app, "settings-changed", move |_| later(&handle, false));
    later(app, true);
    let app = app.clone();
    crate::background::aside(move || while look_after_helper(&app) {});
}

/// The helper can die too: once a minute it is looked at and replaced. False when Mac_into_pc closes.
fn look_after_helper(app: &AppHandle) -> bool {
    std::thread::sleep(Duration::from_secs(61)); // `helper` itself tries only once a minute
    let closed = lock(&FRAMES).closed();
    let on = { let st = app.state::<AppState>(); let s = lock(&st.settings); s.frames || s.cursor || s.genie || s.caps || s.glassy || s.desktop || s.folders }; // all it puts back
    if on && !closed && state::helper(app) { crate::settings::helper_is_back(app); } // says in the log when it cannot
    !closed
}

/// Not on the thread that tells. The setting is read under the lock, so the last change wins.
fn later(app: &AppHandle, first: bool) {
    let app = app.clone();
    crate::background::aside(move || {
        let mut frames = lock(&FRAMES);
        if first && !frames.closed() { vt_win::frames::restore_all(); } // what a run that ended badly left behind
        let wanted = lock(&app.state::<AppState>().settings).frames;
        // They outlive a crash of ours, so the helper that takes them back must be there first.
        let start = || if state::helper(&app) { vt_win::frames::start() } else { Err("Windows keep their own look: the safety helper did not start.".into()) };
        match frames.set(wanted, start) { Ok(()) => crate::settings::runs(&app, &["frames"]), Err(e) => { log(&e); crate::settings::refused(&app, &["frames"], e); } }
    });
}

pub fn stop() { lock(&FRAMES).close(); }
