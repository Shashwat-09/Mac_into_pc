//! Mac-like mouse pointers while the setting `cursor` is on. The work is in vt_win::cursor.
use crate::state::{self, lock, log, AppState};
use std::{
    sync::{atomic::{AtomicU64, Ordering::SeqCst}, Mutex},
    time::Duration,
};
use tauri::{AppHandle, Manager};
use vt_win::{cursor::{self, Pointers}, desk::{self, Signal}};

/// `closed`: Mac_into_pc is closing, and nothing starts them again.
struct Held { on: Option<Pointers>, ears: Option<desk::Listener>, closed: bool }
static HELD: Mutex<Held> = Mutex::new(Held { on: None, ears: None, closed: false });

/// After these Windows has put its own pointers back, or they need another size.
fn undoes_ours(s: Signal) -> bool { matches!(s, Signal::Display | Signal::Theme | Signal::Locked(false) | Signal::Screen(true) | Signal::Resumed) }

/// Never in a safe run: there nothing on the desktop may change.
pub fn start(app: &AppHandle) {
    if app.state::<AppState>().safe { return; }
    let handle = app.clone();
    crate::native::hear(app, "settings-changed", move |_| {
        // Not on the thread that tells: it may be the one of the windows.
        let app = handle.clone();
        crate::background::aside(move || follow(&app, false));
    });
    let app = app.clone();
    crate::background::aside(move || {
        follow(&app, false);
        if lock(&HELD).on.is_none() { cursor::restore(); } // a run that crashed may have left ours
        let handle = app.clone();
        match desk::listen(move |s| if undoes_ours(s) { soon(&handle) }) {
            Ok(ears) => {
                let mut held = lock(&HELD);
                if !held.closed { held.ears = Some(ears); }
            }
            Err(e) => log(&e),
        }
    });
}

/// A new theme or screen comes as a row of messages, and Windows loads its pointers somewhere among them: once, after the last.
fn soon(app: &AppHandle) {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let mine = LAST.fetch_add(1, SeqCst) + 1;
    let app = app.clone();
    crate::background::aside(move || {
        std::thread::sleep(Duration::from_millis(800));
        if LAST.load(SeqCst) == mine { follow(&app, true); }
    });
}

/// The setting is read under the lock, so the last change wins whatever the order of the threads.
fn follow(app: &AppHandle, again: bool) {
    let mut held = lock(&HELD);
    let st = app.state::<AppState>();
    if held.closed || !lock(&st.settings).cursor || !cursor::allowed() {
        held.on = None; // dropping them puts the user's own back
        return;
    }
    let scale = vt_win::primary_monitor().1;
    let done = match &held.on {
        Some(p) if again => p.again(scale),
        Some(_) => Ok(()),
        // They outlive a crash of ours, so the helper that puts the user's own back must be there first.
        None if !state::helper(app) => Err("the pointers stay as they are: the safety helper did not start".into()),
        None => cursor::start_in(Some(&st.dir.join("pointers")), scale).map(|p| held.on = Some(p)),
    };
    match done { Ok(()) => crate::settings::runs(app, &["cursor"]), Err(e) => { log(&e); crate::settings::refused(app, &["cursor"], e); } }
}

pub fn stop() {
    let ears = {
        let mut held = lock(&HELD);
        held.closed = true;
        held.on = None;
        held.ears.take()
    };
    drop(ears);
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{imageops, Rgb, RgbImage};

    #[test]
    fn set_again_after_what_undoes_them() {
        for s in [Signal::Display, Signal::Theme, Signal::Locked(false), Signal::Screen(true), Signal::Resumed] { assert!(undoes_ours(s), "{s:?}"); }
        for s in [Signal::Locked(true), Signal::Screen(false), Signal::Power, Signal::Explorer] { assert!(!undoes_ours(s), "{s:?}"); }
    }

    fn lay(on: &mut RgbImage, p: &vt_win::shot::Pixels, x: u32, y: u32) {
        for (i, c) in p.rgba.as_chunks::<4>().0.iter().enumerate() {
            let at = on.get_pixel_mut(x + i as u32 % p.w, y + i as u32 / p.w);
            for k in 0..3 { at.0[k] = ((c[k] as u32 * c[3] as u32 + at.0[k] as u32 * (255 - c[3] as u32) + 127) / 255) as u8; }
        }
    }

    /// All pointers on white, grey and black, to look at: into the folder MAC_INTO_PC_PICTURES when that is set.
    #[test]
    fn pictures_of_all_pointers() {
        let ground = [("white", 255), ("grey", 128), ("black", 0)];
        let wide = cursor::ALL.len() as u32 * 104;
        for (name, g) in ground {
            let mut sheet = RgbImage::from_pixel(wide, 280, Rgb([g; 3]));
            let mut y = 8;
            for size in [32, 48, 64, 96] {
                for (i, what) in cursor::ALL.into_iter().enumerate() { lay(&mut sheet, &cursor::picture(what, size, 4), i as u32 * 104 + 4, y); }
                y += size + 8;
            }
            assert!(sheet.pixels().any(|p| p.0 != [g; 3]));
            let mut near = RgbImage::from_pixel(cursor::ALL.len() as u32 * 48, 48, Rgb([g; 3]));
            for (i, what) in cursor::ALL.into_iter().enumerate() { lay(&mut near, &cursor::picture(what, 48, 4), i as u32 * 48, 0); }
            let Some(dir) = std::env::var_os("MAC_INTO_PC_PICTURES").map(std::path::PathBuf::from) else { continue };
            std::fs::create_dir_all(&dir).unwrap();
            sheet.save(dir.join(format!("pointers-{name}.png"))).unwrap();
            imageops::resize(&near, near.width() * 3, 144, imageops::FilterType::Nearest).save(dir.join(format!("pointers-{name}-near.png"))).unwrap();
        }
    }
}
