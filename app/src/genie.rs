//! Windows pour into the dock. The drawing is in vt_win::genie; here is where the icons are, and when it runs.
use crate::state::{self, lock, log, AppState};
use serde::Deserialize;
use std::{path::{Path, PathBuf}, sync::{Arc, Mutex}};
use tauri::{AppHandle, Manager};
use vt_win::{genie::{self, Genie, WindowsAnimation}, Rect};

/// An icon on the dock: css px in the dock window.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Slot { pub hwnds: Vec<i64>, pub x: f64, pub y: f64, pub w: f64, pub h: f64 }

static SLOTS: Mutex<Vec<Slot>> = Mutex::new(Vec::new());

struct Run { genie: Option<Arc<Genie>>, marker: Option<PathBuf>, starting: bool, closed: bool }
/// Never held while the thread of the effect starts or ends: that thread may hang inside Windows.
static RUN: Mutex<Run> = Mutex::new(Run { genie: None, marker: None, starting: false, closed: false });

/// Where the dock is: physical px, except `icon`.
struct Dock { place: Rect, monitor: Rect, scale: f64, shown: bool, icon: f64 }

/// Where a window goes: into its icon, else to the middle of the dock's lower edge.
/// When two icons stand for it, the one with fewer windows is meant for it alone.
fn goal(slots: &[Slot], hwnd: i64, dock: &Dock) -> Rect {
    let px = |v: f64| (v * dock.scale).round() as i32;
    let good = |s: &&Slot| s.hwnds.contains(&hwnd) && [s.x, s.y, s.w, s.h].iter().all(|v| v.is_finite()) && s.w >= 1.0 && s.h >= 1.0;
    let placed = dock.place.w > 0 && dock.place.h > 0;
    let area = if placed { dock.place } else { dock.monitor };
    match slots.iter().filter(good).min_by_key(|s| s.hwnds.len()) {
        Some(s) if dock.shown && placed => Rect { x: area.x + px(s.x), y: area.y + px(s.y), w: px(s.w), h: px(s.h) },
        _ => {
            let (w, h) = (px(dock.icon), px(4.0));
            Rect { x: area.x + (area.w - w) / 2, y: area.y + area.h - h, w, h }
        }
    }
}

/// Only short locks and no call to the UI thread, which may be waiting in `stop`.
fn find(app: &AppHandle, hwnd: i64) -> Option<Rect> {
    let st = app.try_state::<AppState>()?;
    let (place, shown) = { let m = lock(&st.mouse); (m.bars[1].place, m.dock_shown) };
    let (monitor, scale) = *lock(&st.monitor);
    let icon = lock(&st.settings).icon_size as f64;
    Some(goal(&lock(&SLOTS), hwnd, &Dock { place, monitor, scale, shown, icon }))
}

/// Windows' animation comes back first, whatever becomes of the thread.
fn end(close: bool) {
    let genie = {
        let mut run = lock(&RUN);
        run.closed |= close;
        if let Some(marker) = &run.marker {
            if let Err(e) = genie::animation_back(marker, &WindowsAnimation) { log(&e); }
        }
        run.genie.take()
    };
    if let Some(g) = genie { let_go(&g); }
}

fn let_go(g: &Genie) { if !g.stop() { log("the thread of the genie did not end in time"); } }

fn wanted(run: &Run, app: &AppHandle) -> bool { !run.closed && lock(&app.state::<AppState>().settings).genie }

/// Make the effect follow its setting.
fn follow(app: &AppHandle) {
    let mut run = lock(&RUN);
    // Whoever is starting it looks at the setting again afterwards.
    if run.starting || wanted(&run, app) == run.genie.is_some() { return; }
    if run.genie.is_some() {
        drop(run);
        end(false);
        return follow(app); // it may have been switched on again meanwhile
    }
    let Some(marker) = run.marker.clone() else { return };
    run.starting = true;
    drop(run);
    let theirs = app.clone();
    // Windows' animation stays off when we are ended by force, so the helper that switches it on again must be there first.
    let started = if state::helper(app) { genie::start(genie::Ground::default(), move |hwnd| find(&theirs, hwnd)) } else { Err("the safety helper did not start".into()) };
    let failed = |e: String| { log(&format!("windows do not pour into the dock: {e}")); crate::settings::refused(app, &["genie"], e); };
    let mut run = lock(&RUN);
    run.starting = false;
    let g = match started { Ok(g) => g, Err(e) => return failed(e) };
    if wanted(&run, app) {
        // Windows' own animation goes last: it stays when ours does not work.
        match genie::animation_off(&marker, &WindowsAnimation) {
            Ok(()) => { run.genie = Some(Arc::new(g)); return crate::settings::runs(app, &["genie"]); }
            Err(e) => failed(e),
        }
    }
    drop(run);
    let_go(&g);
}

fn marker(dir: &Path) -> PathBuf { dir.join("minimize-animation.txt") }
/// Windows' own animation is back if a run that ended badly left it off. Needs no app: for the helper and every start.
pub fn rescue(dir: &Path) {
    if let Err(e) = genie::animation_back(&marker(dir), &WindowsAnimation) { log(&e); }
}

pub fn start(app: &AppHandle) {
    let st = app.state::<AppState>();
    rescue(&st.dir); // in a safe run too: this only puts something back
    if st.safe { return; }
    lock(&RUN).marker = Some(marker(&st.dir));
    let theirs = app.clone();
    crate::native::hear(app, "settings-changed", move |_| { let app = theirs.clone(); crate::background::aside(move || follow(&app)); }); // it may wait for Windows
    let theirs = app.clone();
    crate::background::aside(move || follow(&theirs)); // the start of Mac_into_pc does not wait for it
}

/// For good: called when Mac_into_pc closes, possibly twice.
pub fn stop() { end(true); }

/// Let a minimised window pour out of its icon; when this returns the caller restores it. Takes 380 ms, 1 s at most.
/// Windows tells about a restored window only when it is already there, so this has to be asked for beforehand.
pub fn pour_out(hwnd: i64) -> bool {
    let genie = lock(&RUN).genie.clone();
    genie.is_some_and(|g| g.pour(hwnd, genie::Way::Out))
}

#[tauri::command]
pub fn dock_slots(_app: AppHandle, slots: Vec<Slot>) { *lock(&SLOTS) = slots; }

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(hwnds: &[i64], x: f64) -> Slot { Slot { hwnds: hwnds.to_vec(), x, y: 392.0, w: 48.0, h: 48.0 } }
    fn dock() -> Dock {
        Dock { place: Rect { x: 0, y: 390, w: 1920, h: 690 }, monitor: Rect { x: 0, y: 0, w: 1920, h: 1080 }, scale: 1.5, shown: true, icon: 48.0 }
    }
    const MIDDLE: Rect = Rect { x: 924, y: 1074, w: 72, h: 6 };

    #[test]
    fn a_window_goes_to_its_icon_in_physical_pixels() {
        let slots = [slot(&[1, 2], 400.0), slot(&[3], 454.0)];
        assert_eq!(goal(&slots, 2, &dock()), Rect { x: 600, y: 978, w: 72, h: 72 });
        assert_eq!(goal(&slots, 3, &dock()), Rect { x: 681, y: 978, w: 72, h: 72 });
    }

    #[test]
    fn its_own_icon_comes_before_the_one_of_its_app() {
        let slots = [slot(&[1, 2, 3], 400.0), slot(&[2], 700.0)];
        assert_eq!(goal(&slots, 2, &dock()).x, 1050);
        assert_eq!(goal(&slots, 1, &dock()).x, 600);
    }

    #[test]
    fn without_an_icon_it_goes_to_the_middle_of_the_lower_edge() {
        assert_eq!(goal(&[], 1, &dock()), MIDDLE);
        assert_eq!(goal(&[slot(&[5], 400.0)], 1, &dock()), MIDDLE);
        assert_eq!(goal(&[slot(&[1], 400.0)], 1, &Dock { shown: false, ..dock() }), MIDDLE, "the dock is away");
        let nowhere = Rect { x: 0, y: 0, w: 0, h: 0 };
        assert_eq!(goal(&[slot(&[1], 400.0)], 1, &Dock { place: nowhere, ..dock() }), MIDDLE, "the dock has no place yet");
    }

    #[test]
    fn broken_slots_are_passed_over() {
        let bad = [Slot { x: f64::NAN, ..slot(&[1], 0.0) }, Slot { w: 0.0, ..slot(&[1], 0.0) }, Slot { h: -4.0, ..slot(&[1], 0.0) }];
        assert_eq!(goal(&bad, 1, &dock()), MIDDLE);
    }

    #[test]
    fn a_dock_on_a_screen_that_does_not_begin_at_zero() {
        let d = Dock { place: Rect { x: -1280, y: 200, w: 1280, h: 460 }, scale: 1.0, ..dock() };
        assert_eq!(goal(&[slot(&[1], 100.0)], 1, &d), Rect { x: -1180, y: 592, w: 48, h: 48 });
    }
}
