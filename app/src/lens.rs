//! The glass of the dock while a window lies behind it: Windows blurs that live (`vt_win::lens`). The mouse thread sees whether
//! there is one, and dock.js says where its plate is. Over the bare desktop the plate stays clear, as on the Mac.
use serde::Deserialize;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use vt_win::lens::{self, Place};
use vt_win::{glassy, Rect};

use crate::mouse::CssRect;
use crate::native::{self, Word};
use crate::state::{lock, AppState};
use crate::windows_ui::{self, px};

/// Css px in the dock window.
#[derive(Deserialize, Clone, Copy)]
pub struct Plate { pub x: f64, pub y: f64, pub w: f64, pub h: f64, pub r: f64 }

fn place(p: Plate, scale: f64) -> Place {
    let px = |v: f64| (v * scale) as f32;
    Place { x: px(p.x), y: px(p.y), w: px(p.w), h: px(p.h), r: px(p.r) }
}

/// `plate`: null takes it away. `low`: css px it stands lower while the dock is away. `still`: reduced motion.
/// Answers whether there is glass now.
/// Not async: it belongs on the thread of the windows.
#[tauri::command]
pub fn dock_glass(app: AppHandle, window: WebviewWindow, plate: Option<Plate>, low: f64, still: bool) -> Result<bool, String> {
    if window.label() != "dock" { return Err("Only the dock has this glass.".into()); }
    let Some(h) = windows_ui::hwnd(&window) else { return Ok(false) };
    let scale = window.scale_factor().unwrap_or(1.0);
    let there = lens::set(h.0 as i64, plate.map(|p| place(p, scale)), (low * scale) as f32, still);
    if !there {
        crate::background::aside(move || {
            std::thread::sleep(std::time::Duration::from_millis(lens::REST_AFTER));
            let _ = app.run_on_main_thread(lens::rest);
        });
    }
    Ok(there)
}

/// The same for a dock that is drawn here. `plate`: css px in its own window, `hwnd`. On the thread of that window, which has to call
/// `rest` there `lens::REST_AFTER` ms after the answer was false.
#[allow(dead_code)] // until the dock is drawn here
pub fn glass(hwnd: isize, scale: f64, plate: Option<Plate>, low: f64, still: bool) -> bool {
    lens::set(hwnd as i64, plate.map(|p| place(p, scale)), (low * scale) as f32, still)
}
#[allow(unused_imports)] // the same
pub use vt_win::lens::{rest, REST_AFTER};

/// What the mouse thread remembers: what the page was told.
#[derive(Default)]
pub struct Behind { told: Option<bool> }

impl Behind {
    /// Its page is new and knows nothing.
    pub fn forget(&mut self) { self.told = None; }

    /// Also right before the dock comes up, so that its glass comes with it.
    pub fn look(&mut self, app: &AppHandle) {
        let st = app.state::<AppState>();
        let scale = lock(&st.monitor).1;
        let (window, plate) = { let m = lock(&st.mouse); (m.bars[1].place, m.plate.filter(|_| m.bars[1].hot.is_some())) };
        let Some(plate) = plate else { return self.forget() };
        // Glass that Windows stops making (the battery saver), or makes again, is news too.
        let now = glassy::glass_now() && lens::window_in(on_screen(window, plate, scale));
        if self.told != Some(now) {
            self.told = Some(now);
            if !native::tell("dock", Word::Behind(now)) { let _ = app.emit_to("dock", "dock-behind", now); }
        }
    }
}

fn on_screen(window: Rect, p: CssRect, scale: f64) -> Rect {
    Rect { x: window.x + px(p.x, scale), y: window.y + px(p.y, scale), w: px(p.w, scale), h: px(p.h, scale) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plate_is_looked_for_where_it_is_seen() {
        let dock = Rect { x: 0, y: 460, w: 2560, h: 1140 };
        assert_eq!(on_screen(dock, CssRect { x: 406.0, y: 681.0, w: 888.0, h: 74.0 }, 1.5), Rect { x: 609, y: 1482, w: 1332, h: 111 });
        assert_eq!(place(Plate { x: 10.0, y: 20.0, w: 100.0, h: 74.0, r: 23.0 }, 1.5), Place { x: 15.0, y: 30.0, w: 150.0, h: 111.0, r: 34.5 });
    }

    /// At every scale and size of the icons: only then does the dock stay clear over the bare desktop below a maximized window.
    #[test]
    fn a_window_that_leaves_the_dock_its_place_is_not_behind_it() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 2.5] {
            for icon in 36..=72 {
                let (whole, snap) = (px(760.0, scale), |v: f64| (v * scale).round() / scale);
                let dock = Rect { x: 0, y: 2160 - whole, w: 3840, h: whole };
                let (h, edge) = (snap(f64::from(icon) * 74.0 / 54.0), snap(5.0)); // layout() in dock.js
                let plate = on_screen(dock, CssRect { x: 383.0, y: f64::from(whole) / scale - edge - h, w: 635.0, h }, scale);
                let ends = |y: i32| lens::meet(plate, Rect { x: 0, y: 0, w: 3840, h: y });
                let free = 2160 - px(windows_ui::shelf(icon), scale);
                assert!(!ends(free), "{scale}, {icon}: {plate:?}, a window down to {free}");
                assert!(ends(free + 8) && ends(2160), "{scale}, {icon}: a window that lies in it");
            }
        }
    }
}
