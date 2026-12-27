//! Atlas is the Dynamic Island: while it runs, the middle of our menu bar stays free and our bar stays under it.
//! Its window is only looked at. The one window that moves is ours.
use crate::{background::guard, state::{lock, AppState}, windows_ui};
use serde::Serialize;
use std::{sync::Mutex, time::Duration};
use tauri::{AppHandle, Emitter, Manager};
use vt_win::Rect;
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MonitorFromWindow, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Css px in the menu bar.
#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
pub struct Gap { pub x: f64, pub w: f64 }

/// The widest Atlas is at rest, and on each side how far it grows under the pointer with a little air.
const WIDTH: f64 = 340.0 + 2.0 * 15.0;

static NOW: Mutex<Option<Gap>> = Mutex::new(None);

pub fn start(app: &AppHandle) {
    let app = app.clone();
    crate::background::aside(move || {
        let mut bar = None;
        loop {
            guard(|| look(&app, &mut bar));
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

#[tauri::command]
pub fn island(_app: AppHandle) -> Option<Gap> { *lock(&NOW) }

/// `bar`: our menu bar window. That of a page is asked for once, since the thread of the windows answers; one that is drawn here may be a new one.
fn look(app: &AppHandle, bar: &mut Option<isize>) {
    if crate::native::has("menubar") || bar.is_none_or(|b| !unsafe { IsWindow(Some(HWND(b as _))) }.as_bool()) {
        *bar = windows_ui::part(app, "menubar").map(|h| h.0 as isize);
    }
    let Some(bar) = bar.map(|b| HWND(b as _)) else { return };
    let st = app.state::<AppState>();
    let wanted = lock(&st.settings).island;
    let scale = lock(&st.monitor).1;
    let atlas = if wanted { find() } else { None };
    let now = atlas.and_then(|a| gap(place(a)?, place(bar)?, scale));
    let changed = std::mem::replace(&mut *lock(&NOW), now) != now;
    if changed { let _ = app.emit("island-changed", now); }
    if let Some(a) = atlas { stay_below(app, bar, a); }
}

fn place(h: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r) }.ok()?;
    Some(Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top })
}

/// Whole css px, so that the same place is always the same answer. None: Atlas is not over the bar.
fn gap(atlas: Rect, bar: Rect, scale: f64) -> Option<Gap> {
    let middle = atlas.x as f64 + atlas.w as f64 / 2.0 - bar.x as f64;
    let over = scale > 0.0 && middle > 0.0 && middle < bar.w as f64 && atlas.y < bar.y + bar.h && atlas.y + atlas.h > bar.y;
    over.then(|| Gap { x: (middle / scale - WIDTH / 2.0).round(), w: WIDTH })
}

// ---------- finding it ----------
fn is_atlas(exe: &str) -> bool { exe.rsplit(['\\', '/']).next().is_some_and(|n| n.eq_ignore_ascii_case("buddy-island.exe")) }

/// The program of a window. None: Windows does not say.
pub fn exe_of(h: HWND) -> Option<String> {
    let mut pid = 0;
    let mut path = [0u16; 1024];
    let mut n = path.len() as u32;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let read = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut n);
        let _ = CloseHandle(p);
        read.ok()?;
    }
    Some(String::from_utf16_lossy(&path[..(n as usize).min(path.len())]))
}

fn find() -> Option<HWND> {
    let mut last = None;
    for _ in 0..32 {
        let h = unsafe { FindWindowExW(None, last, PCWSTR::null(), w!("Atlas")) }.ok()?;
        let here = unsafe { IsWindowVisible(h).as_bool() && MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) == MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
        if here && exe_of(h).is_some_and(|e| is_atlas(&e)) { return Some(h); }
        last = Some(h);
    }
    None
}

// ---------- who is on top ----------
/// `a` lies above `b`. `next`: the window below the given one.
fn above<T: PartialEq + Copy>(a: T, b: T, next: impl Fn(T) -> Option<T>) -> bool {
    std::iter::successors(Some(a), |h| next(*h)).skip(1).take(4000).any(|h| h == b)
}

/// Only when it is above, so that two programs never push each other up in turns.
fn stay_below(app: &AppHandle, bar: HWND, atlas: HWND) {
    unsafe {
        // Under a window that is not always on top we would lose that ourselves.
        if !IsWindowVisible(bar).as_bool() || GetWindowLongPtrW(atlas, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0 { return; }
        if !above(bar, atlas, |h| GetWindow(h, GW_HWNDNEXT).ok()) { return; }
        let open = |l: &str| app.get_webview_window(l).is_some_and(|w| w.is_visible().unwrap_or(false));
        if open("panel") || open("banner") { return; }
        let _ = SetWindowPos(bar, Some(atlas), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gap_lies_around_the_middle_of_atlas() {
        let bar = Rect { x: 0, y: 0, w: 2560, h: 51 };
        let atlas = Rect { x: 710, y: 0, w: 1140, h: 930 }; // 760x620 at 150%
        assert_eq!(gap(atlas, bar, 1.5), Some(Gap { x: 668.0, w: 370.0 }));
        assert_eq!(gap(Rect { x: 1710, ..atlas }, Rect { x: 1000, ..bar }, 1.5), Some(Gap { x: 668.0, w: 370.0 }), "from the left edge of the bar");
        assert_eq!(gap(Rect { x: 3000, ..atlas }, bar, 1.5), None, "beside the bar");
        assert_eq!(gap(Rect { y: 400, ..atlas }, bar, 1.5), None, "below the bar");
        assert_eq!(gap(atlas, bar, 0.0), None);
    }

    #[test]
    fn atlas_is_known_by_its_program_and_not_only_by_its_title() {
        assert!(is_atlas("C:\\Apps\\Buddy-Island.exe") && is_atlas("buddy-island.exe"));
        assert!(!is_atlas("C:\\buddy-island.exe\\other.exe") && !is_atlas("C:\\Apps\\not-buddy-island.exe") && !is_atlas(""));
    }

    #[test]
    fn above_means_earlier_in_the_order_from_the_top() {
        let order = [3, 1, 7, 5];
        let next = |h: i32| order.iter().position(|o| *o == h).and_then(|i| order.get(i + 1)).copied();
        assert!(above(3, 5, next) && above(1, 7, next));
        assert!(!above(5, 3, next) && !above(3, 3, next) && !above(9, 3, next));
        assert!(!above(1, 2, |_| Some(1)), "a list that never ends");
    }
}
