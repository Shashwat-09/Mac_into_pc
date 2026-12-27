//! The panel at the green window button: Move & Resize, Fill & Arrange, Full Screen. Also makes the window for questions
//! (`menus::ask`), which has the same page.
//!
//! `Tile` says when the panel shows, stays and goes, by a clock that is handed in. One thread runs it, and only as long as the
//! pointer is at the button or the panel is there. The page only draws and says which sign was pressed.
use crate::{backdrop::{self, Glass}, background::guard, commands::run, menus, settings::Skin, state::{self, lock, AppState}, windows_ui::{self, px}};
use serde::Serialize;
use std::{sync::{Condvar, Mutex}, time::{Duration, Instant}};
use tauri::{webview::NewWindowResponse, AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use vt_win::Rect;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

const TILE: &str = "tile";
/// Css px. The sheet, the second menu beside it, and the room for the shadow in the window. Same values as in ui/tile.css.
const SIZE: (f64, f64) = (240.0, 192.0);
const SUB: f64 = 143.0;
const SUB_H: f64 = 82.0;
const SIDE: f64 = 30.0;
const ABOVE: f64 = 30.0;
const UNDER: f64 = 44.0;
/// From the left edge of the sheet to the tip of its arrow, how high that is, and the air between the tip and the button.
const TIP: f64 = 26.7;
const ARROW: f64 = 10.0;
const AIR: f64 = 3.0;
const EDGE: f64 = 8.0;
/// How far around the sheet its glass looks.
const LOOK: f64 = 48.0;

/// So long it still rests on the button after `hover`, which is told after 450 ms (vt_win::lights): half a second in all, as on a Mac.
/// So long it may be beside both, and so long the fading takes.
const REST: Duration = Duration::from_millis(50);
const GRACE: Duration = Duration::from_millis(300);
const FADE: Duration = Duration::from_millis(180);
const LOOKS: Duration = Duration::from_millis(40);
/// Until the pointer is on the sheet: a press there must not go to what is under it.
const NEAR: Duration = Duration::from_millis(12);

// ---------- where ----------
/// Physical: the window and its sheet. Css px from the left edge of the sheet: the tip of the arrow. above: the sheet stands over the
/// button, its arrow points down. left: the second menu opens at the left.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place { window: Rect, sheet: Rect, sub: Rect, tip: f64, above: bool, left: bool }

fn tile_place(button: Rect, work: Rect, k: f64) -> Place {
    let (w, h, edge) = (px(SIZE.0, k), px(SIZE.1, k), px(EDGE, k));
    let middle = button.x + button.w / 2;
    let x = (middle - px(TIP, k)).min(work.x + work.w - edge - w).max(work.x + edge);
    let off = px(AIR + ARROW, k);
    let (under, over) = (button.y + button.h + off, button.y - off - h);
    let above = under + h > work.y + work.h - edge && over >= work.y + edge;
    let y = if above { over } else { under };
    let sheet = Rect { x, y, w, h };
    let left = x + w + px(SUB, k) > work.x + work.w - edge;
    let (sub_w, sub_h, side, top) = (px(SUB, k), px(SUB_H, k), px(SIDE, k), px(ABOVE, k));
    // Its first line stands at the height of Full Screen.
    let sub = Rect { x: if left { x - sub_w } else { x + w }, y: y + h - px(33.0, k), w: sub_w, h: sub_h };
    let (from, to) = (sheet.x.min(sub.x), (sheet.x + w).max(sub.x + sub_w));
    let window = Rect { x: from - side, y: y - top, w: to - from + 2 * side, h: top + (sub.y + sub_h - y).max(h) + px(UNDER, k) };
    Place { window, sheet, sub, tip: ((middle - x) as f64 / k).clamp(23.0, SIZE.0 - 23.0), above, left }
}

fn within(r: Rect, (x, y): (i32, i32), more: i32) -> bool { x >= r.x - more && x < r.x + r.w + more && y >= r.y - more && y < r.y + r.h + more }

// ---------- when ----------
#[derive(Debug, Clone, Copy, PartialEq)]
enum Stage { Gone, Resting(Instant), Here { out: Option<Instant> }, Fading(Instant) }
#[derive(Debug, PartialEq)]
enum Next { Open, Fade, Hide, Wait(Duration), End }
/// The pointer, whether a mouse button is down, and whether the window is still there to be moved.
#[derive(Debug, Clone, Copy)]
struct Glance { at: (i32, i32), down: bool, there: bool }

struct Tile {
    stage: Stage,
    on: Option<(isize, Rect)>,
    place: Option<Place>,
    /// The second menu is open.
    sub: bool,
    /// The green button was pressed: the panel stays away until the pointer leaves it.
    shut: Option<isize>,
    runs: bool,
    v: u64,
}
static NOW: Mutex<Tile> = Mutex::new(Tile::new());
static WAKE: Condvar = Condvar::new();

impl Tile {
    const fn new() -> Tile { Tile { stage: Stage::Gone, on: None, place: None, sub: false, shut: None, runs: false, v: 0 } }
    /// True: a thread is needed.
    fn hover(&mut self, hwnd: isize, button: Rect, now: Instant) -> bool {
        if self.shut.is_some_and(|h| h != hwnd) { self.shut = None; }
        if self.shut.is_some() { return false; }
        let same = self.on.is_some_and(|(h, _)| h == hwnd);
        match self.stage {
            Stage::Gone => self.stage = Stage::Resting(now),
            Stage::Resting(_) if !same => self.stage = Stage::Resting(now),
            // At the button of another window: this one goes, and the next look at that button opens it there.
            Stage::Here { .. } if !same => { self.stage = Stage::Fading(now); return false; }
            Stage::Here { ref mut out } => *out = None,
            _ => {}
        }
        if !matches!(self.stage, Stage::Fading(_)) { self.on = Some((hwnd, button)); }
        !std::mem::replace(&mut self.runs, true)
    }
    fn leave(&mut self) {
        self.shut = None;
        if matches!(self.stage, Stage::Resting(_)) { self.stage = Stage::Gone; }
    }
    fn opened(&mut self, place: Option<Place>) {
        self.place = place;
        self.sub = false;
        if place.is_none() { self.stage = Stage::Gone; }
    }
    /// Is the pointer on what can be seen of the panel? Its window is larger, and its clear margin lies over the window buttons.
    fn hot(&self, at: (i32, i32)) -> bool {
        matches!(self.stage, Stage::Here { .. }) && self.place.is_some_and(|p| within(p.sheet, at, 0) || (self.sub && within(p.sub, at, 0)))
    }
    /// After a press: it goes at once, also when the pointer is still on it.
    fn done(&mut self, now: Instant) { if matches!(self.stage, Stage::Here { .. }) { self.stage = Stage::Fading(now); } }

    fn step(&mut self, now: Instant, g: Glance, k: f64) -> Next {
        let button = self.on.map_or(Rect { x: 0, y: 0, w: 0, h: 0 }, |(_, r)| r);
        let more = px(3.0, k);
        match self.stage {
            Stage::Gone => Next::End,
            Stage::Resting(since) => {
                if g.down || !g.there {
                    if g.down { self.shut = self.on.map(|(h, _)| h); }
                    self.stage = Stage::Gone;
                    return Next::End;
                }
                if !within(button, g.at, more) { self.stage = Stage::Gone; return Next::End; }
                let rested = now.duration_since(since);
                if rested < REST { return Next::Wait((REST - rested).min(LOOKS)); }
                self.stage = Stage::Here { out: None };
                self.v += 1;
                Next::Open
            }
            Stage::Here { out } => {
                let Some(p) = self.place else { self.stage = Stage::Gone; return Next::Hide };
                let on_sheet = within(p.sheet, g.at, 0) || (self.sub && within(p.sub, g.at, 0));
                let on_button = within(button, g.at, more);
                if g.down && !on_sheet {
                    if on_button { self.shut = self.on.map(|(h, _)| h); }
                    self.stage = Stage::Fading(now);
                    return Next::Fade;
                }
                if !g.there { self.stage = Stage::Fading(now); return Next::Fade; }
                // Between the two lies the arrow.
                let (top, bottom) = if p.above { (p.sheet.y + p.sheet.h, button.y) } else { (button.y + button.h, p.sheet.y) };
                let bridge = Rect { x: button.x - more, y: top, w: button.w + 2 * more, h: bottom - top };
                let out = if on_sheet || on_button || within(bridge, g.at, more) { None } else { Some(out.unwrap_or(now)) };
                self.stage = Stage::Here { out };
                if out.is_some_and(|t| now.duration_since(t) >= GRACE) { self.stage = Stage::Fading(now); return Next::Fade; }
                Next::Wait(if on_sheet { LOOKS } else { NEAR })
            }
            Stage::Fading(since) => {
                let gone = now.duration_since(since);
                if gone < FADE { return Next::Wait(FADE - gone); }
                (self.stage, self.place, self.sub) = (Stage::Gone, None, false);
                Next::Hide
            }
        }
    }
}

/// The pointer rests on the green button of `hwnd`. `button`: where it is, physical pixels.
pub fn hover(app: &AppHandle, hwnd: isize, button: Rect) {
    if app.state::<AppState>().safe || button.w <= 0 { return; }
    let start = lock(&NOW).hover(hwnd, button, Instant::now());
    WAKE.notify_all();
    if !start { return; }
    let app = app.clone();
    let begun = std::thread::Builder::new().name("tile".into()).spawn(move || {
        if guard(|| live(&app)).is_none() { // something broke: the panel must not stay
            { let mut t = lock(&NOW); (t.stage, t.place, t.runs) = (Stage::Gone, None, false); }
            hide(&app);
        }
    });
    if begun.is_err() { lock(&NOW).runs = false; }
}
/// It left the button. The panel stays while the pointer is on it.
pub fn leave(_app: &AppHandle) {
    lock(&NOW).leave();
    WAKE.notify_all();
}

fn spot_of(h: isize) -> [i32; 4] {
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(HWND(h as _), &mut r) };
    [r.left, r.top, r.right, r.bottom]
}

/// Some programs fit themselves by a pixel or two.
fn stays(was: [i32; 4], now: [i32; 4]) -> bool { was.iter().zip(now).all(|(a, b)| (a - b).abs() <= 2) }

fn live(app: &AppHandle) {
    let mut faded = false;
    let mut hot = false; // `open` begins so
    // Where the window was when the panel opened. A quick tap on a button is over before anybody looks, but the window has moved then.
    let mut spot = None;
    loop {
        let on = lock(&NOW).on;
        // Never under the lock: Windows may ask the thread of the windows, which may be waiting for us.
        let g = Glance {
            at: vt_win::cursor(),
            down: [VK_LBUTTON, VK_RBUTTON].into_iter().any(|b| unsafe { GetAsyncKeyState(b.0.into()) } < 0),
            there: on.is_some_and(|(h, _)| unsafe { IsWindowVisible(HWND(h as _)).as_bool() && !IsIconic(HWND(h as _)).as_bool() } && spot.is_none_or(|(s, was)| s != h || stays(was, spot_of(h)))),
        };
        let k = on.map_or(1.0, |(_, b)| screen_of(b).1);
        let now_hot = lock(&NOW).hot(g.at);
        if now_hot != hot { hot = !through(app, !now_hot); }
        let mut t = lock(&NOW);
        match t.step(Instant::now(), g, k) {
            Next::Open => {
                (faded, hot) = (false, false);
                let v = t.v;
                drop(t);
                spot = on.map(|(h, _)| (h, spot_of(h))); // before `open`, which takes a while
                let place = on.and_then(|(_, b)| open(app, b, v).map_err(|e| state::log(&format!("the panel at the green button: {e}"))).ok());
                lock(&NOW).opened(place);
            }
            Next::Fade => { drop(t); faded = true; tell(app, None); }
            Next::Hide => { drop(t); spot = None; hide(app); }
            Next::Wait(d) => {
                let fading = matches!(t.stage, Stage::Fading(_)) && !faded;
                drop(WAKE.wait_timeout(t, d).unwrap_or_else(|e| e.into_inner()));
                if fading { faded = true; tell(app, None); }
            }
            Next::End => { t.runs = false; return; }
        }
    }
}

// ---------- the window ----------
/// The work area of the monitor under the button, and its scale.
fn screen_of(button: Rect) -> (Rect, f64) {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dpi, mut same) = (96, 96);
    unsafe {
        let m = MonitorFromPoint(POINT { x: button.x + button.w / 2, y: button.y + button.h / 2 }, MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(m, &mut info);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
    }
    let r = info.rcWork;
    (Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }, dpi as f64 / 96.0)
}

/// For the page. Its places are css px in the window.
#[derive(Debug, Clone, Serialize)]
pub struct Shown { v: u64, glass: Option<Glass>, x: f64, y: f64, tip: f64, above: bool, left: bool }
static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);

fn open(app: &AppHandle, button: Rect, v: u64) -> Result<Place, String> {
    let w = window(app, TILE)?;
    let (work, k) = screen_of(button);
    let p = tile_place(button, work, k);
    let more = px(LOOK, k);
    let look = Rect { x: p.window.x - more, y: p.window.y - more, w: p.window.w + 2 * more, h: p.window.h + 2 * more };
    let solid = lock(&app.state::<AppState>().settings).skin == Skin::Solid;
    let glass = if solid { None } else { backdrop::take(app, TILE, look, p.window, k) };
    windows_ui::place(&w, p.window);
    let shown = Shown { v, glass, x: (p.sheet.x - p.window.x) as f64 / k, y: (p.sheet.y - p.window.y) as f64 / k, tip: p.tip, above: p.above, left: p.left };
    *lock(&SHOWN) = Some(shown.clone());
    through(app, true); // the pointer is still on the button
    w.show().map_err(|e| e.to_string())?; // without the focus, see `quiet_proc`
    tell(app, Some(&shown));
    Ok(p)
}
/// Presses go through the panel to what is under it, or not. True: they do from now on.
fn through(app: &AppHandle, on: bool) -> bool { app.get_webview_window(TILE).is_some_and(|w| w.set_ignore_cursor_events(on).is_ok()) == on }
fn tell(app: &AppHandle, shown: Option<&Shown>) { let _ = app.emit_to(TILE, "tile-changed", shown); }
fn hide(app: &AppHandle) {
    *lock(&SHOWN) = None;
    if let Some(w) = app.get_webview_window(TILE) { let _ = w.hide(); }
    backdrop::drop_shot(app, TILE);
}

/// What the panel shows: for a page that starts after it was opened.
#[tauri::command]
pub fn tile_state(window: WebviewWindow) -> Option<Shown> { if window.label() == TILE { lock(&SHOWN).clone() } else { None } }
/// The pointer rests on the green button of our Finder or of the settings (its place in the page, css px), or left it (none). See ui/window.js.
#[tauri::command]
pub async fn tile_at(app: AppHandle, window: WebviewWindow, button: Option<[f64; 4]>) {
    if !windows_ui::is_finder(window.label()) && window.label() != "settings" { return; }
    let Some(b) = button else { return leave(&app) };
    let (Ok(at), Ok(k), Some(h)) = (window.inner_position(), window.scale_factor(), windows_ui::hwnd(&window)) else { return };
    if let Some(r) = on_screen((at.x, at.y), k, b) { hover(&app, h.0 as isize, r); }
}
fn on_screen((x, y): (i32, i32), k: f64, [left, top, w, h]: [f64; 4]) -> Option<Rect> {
    let sane = [left, top, w, h].iter().all(|v| v.is_finite() && (0.0..=20000.0).contains(v)) && w >= 4.0 && h >= 4.0 && w <= 60.0 && h <= 60.0;
    sane.then(|| Rect { x: x + px(left, k), y: y + px(top, k), w: px(w, k), h: px(h, k) })
}
/// The second menu beside Full Screen is open: the pointer may be there too.
#[tauri::command]
pub fn tile_sub(window: WebviewWindow, open: bool) { if window.label() == TILE { lock(&NOW).sub = open; } }
/// A sign was pressed: `what` is a word of `menus.rs`.
#[tauri::command]
pub async fn tile_do(app: AppHandle, window: WebviewWindow, what: String) -> Result<(), String> {
    if window.label() != TILE { return Err("Only the panel at the green button can do that.".into()); }
    let hwnd = {
        let mut t = lock(&NOW);
        let hwnd = t.on.filter(|_| matches!(t.stage, Stage::Here { .. })).map(|(h, _)| h).ok_or("The panel is closed.")?;
        t.done(Instant::now());
        hwnd
    };
    WAKE.notify_all();
    run(move || menus::for_window(&app, hwnd as i64, &what)).await
}

/// A window of ours over everything: "tile" never takes the keyboard, "alert" does. Made once and then kept hidden. From a worker thread.
pub fn window(app: &AppHandle, label: &str) -> Result<WebviewWindow, String> {
    let _page = crate::native::browser::making();
    static MAKING: Mutex<()> = Mutex::new(());
    let _one = lock(&MAKING);
    if let Some(w) = app.get_webview_window(label) { return Ok(w); }
    create(app, label).map_err(|e| e.to_string())
}

fn create(app: &AppHandle, label: &str) -> tauri::Result<WebviewWindow> {
    let quiet = label == TILE;
    let w = WebviewWindowBuilder::new(app, label, WebviewUrl::App("tile.html".into()))
        .title(if quiet { "Mac_into_pc window sizes" } else { "Mac_into_pc" })
        .inner_size(SIZE.0 + SUB + 2.0 * SIDE, SIZE.1 + ABOVE + UNDER)
        .decorations(false)
        .skip_taskbar(true)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .transparent(true)
        .background_color(tauri::window::Color(0, 0, 0, 0))
        .always_on_top(true)
        .shadow(false)
        .focusable(!quiet)
        .focused(false)
        .visible(false)
        .data_directory(app.state::<AppState>().dir.join("webview"))
        .additional_browser_args(windows_ui::BROWSER)
        .disable_drag_drop_handler()
        .browser_accelerator_keys(false)
        .general_autofill_enabled(false)
        .on_navigation(windows_ui::allowed)
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .build()?;
    if let Some(h) = windows_ui::hwnd(&w) {
        windows_ui::attribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND);
        windows_ui::attribute(h, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
        let raw = h.0 as isize;
        if quiet {
            w.run_on_main_thread(move || unsafe {
                let h = HWND(raw as *mut _);
                if !SetWindowSubclass(h, Some(quiet_proc), 1, 0).as_bool() { state::log("the panel at the green button could not be set up"); }
                SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE)); // quiet_proc adds its styles
            })?;
        }
    }
    Ok(w)
}

unsafe extern "system" fn quiet_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match msg {
        WM_STYLECHANGING if wp.0 as i32 == GWL_EXSTYLE.0 && lp.0 != 0 => {
            let s = &mut *(lp.0 as *mut STYLESTRUCT);
            s.styleNew = (s.styleNew | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) & !WS_EX_APPWINDOW.0;
        }
        WM_WINDOWPOSCHANGING if lp.0 != 0 => (*(lp.0 as *mut WINDOWPOS)).flags |= SWP_NOACTIVATE,
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        _ => {}
    }
    DefSubclassProc(h, msg, wp, lp)
}

#[cfg(test)]
mod tests {
    use super::*;
    const fn r(x: i32, y: i32, w: i32, h: i32) -> Rect { Rect { x, y, w, h } }
    const WORK: Rect = r(0, 34, 1920, 974);

    #[test]
    fn the_panel_hangs_under_the_button_with_its_arrow_at_it() {
        let p = tile_place(r(300, 200, 14, 14), WORK, 1.0);
        assert_eq!((p.sheet, p.tip, p.above, p.left), (r(280, 227, 240, 192), 27.0, false, false));
        assert_eq!((p.sub, p.window), (r(520, 386, 143, 82), r(250, 197, 443, 315)));
        let big = tile_place(r(600, 400, 28, 28), r(0, 68, 3840, 1948), 2.0);
        assert_eq!((big.sheet, big.tip), (r(561, 454, 480, 384), 26.5));
    }

    #[test]
    fn it_stays_on_the_screen_and_the_arrow_at_the_button() {
        for (k, work) in [(1.0, WORK), (1.5, r(0, 51, 1920, 921)), (1.25, r(-1707, -300, 1707, 1013))] {
            let edge = px(EDGE, k);
            for (fx, fy) in [(0.0, 0.0), (0.02, 0.5), (0.5, 0.97), (0.8, 0.3), (0.99, 0.02), (0.99, 0.98)] {
                let b = r(work.x + (work.w as f64 * fx) as i32, work.y + (work.h as f64 * fy) as i32, px(14.0, k), px(14.0, k));
                let p = tile_place(b, work, k);
                let s = p.sheet;
                assert!(s.x >= work.x + edge && s.x + s.w <= work.x + work.w - edge, "{b:?} {p:?}");
                assert!(s.y >= work.y + edge && s.y + s.h <= work.y + work.h - edge, "{b:?} {p:?}");
                assert!(if p.above { s.y + s.h <= b.y } else { s.y >= b.y + b.h }, "never over its button: {p:?}");
                assert!(p.sub.x >= work.x && p.sub.x + p.sub.w <= work.x + work.w, "{p:?}");
                assert!((23.0..=SIZE.0 - 23.0).contains(&p.tip));
                for inner in [s, p.sub] { assert!(inner.x > p.window.x && inner.x + inner.w < p.window.x + p.window.w && inner.y + inner.h < p.window.y + p.window.h); }
            }
        }
        assert!(tile_place(r(900, 990, 14, 14), WORK, 1.0).above);
        assert!(tile_place(r(1700, 100, 14, 14), WORK, 1.0).left);
    }

    #[test]
    fn a_button_of_our_finder_is_found_on_the_screen() {
        assert_eq!(on_screen((100, 50), 1.5, [65.0, 20.0, 14.0, 14.0]), Some(r(198, 80, 21, 21)));
        for bad in [[f64::NAN, 0.0, 14.0, 14.0], [0.0, -5.0, 14.0, 14.0], [0.0, 0.0, 0.0, 14.0], [0.0, 0.0, 900.0, 14.0]] { assert_eq!(on_screen((0, 0), 1.0, bad), None, "{bad:?}"); }
    }

    const BUTTON: Rect = r(300, 200, 14, 14);
    const AT: (i32, i32) = (307, 207);
    fn look(at: (i32, i32)) -> Glance { Glance { at, down: false, there: true } }
    /// An open panel at `BUTTON`, and the moment it opened.
    fn opened(t: Instant) -> (Tile, Place) {
        let mut tile = Tile::new();
        assert!(tile.hover(7, BUTTON, t) && !tile.hover(7, BUTTON, t), "one thread");
        assert!(matches!(tile.step(t, look(AT), 1.0), Next::Wait(_)));
        assert_eq!(tile.step(t + REST, look(AT), 1.0), Next::Open);
        let p = tile_place(BUTTON, WORK, 1.0);
        tile.opened(Some(p));
        (tile, p)
    }

    #[test]
    fn the_buttons_under_its_clear_margin_can_be_pressed() {
        let t = Instant::now();
        let (mut tile, p) = opened(t);
        // Red, yellow and green lie in the window of the panel, and none of them on the panel.
        for x in [267, 287, 307] { assert!(within(p.window, (x, 207), 0) && !tile.hot((x, 207)), "{x}"); }
        let (sheet, sub) = ((p.sheet.x + 5, p.sheet.y + 5), (p.sub.x + 5, p.sub.y + 5));
        assert!(tile.hot(sheet) && !tile.hot(sub));
        tile.sub = true;
        assert!(tile.hot(sub));
        tile.done(t + REST);
        assert!(!tile.hot(sheet), "while it fades nothing is held up");
        assert!(!Tile::new().hot(sheet));
    }

    #[test]
    fn it_goes_when_the_window_has_moved() {
        let was = [450, 300, 2100, 1350];
        assert!(stays(was, was) && stays(was, [449, 300, 2102, 1350]));
        for now in [[0, 0, 2560, 1528], [450, 300, 2100, 1353], [447, 300, 2097, 1350]] { assert!(!stays(was, now), "{now:?}"); }
    }

    #[test]
    fn it_comes_after_a_rest_only() {
        let t = Instant::now();
        opened(t);
        for g in [look((400, 207)), Glance { there: false, ..look(AT) }, Glance { down: true, ..look(AT) }] {
            let mut tile = Tile::new();
            tile.hover(7, BUTTON, t);
            assert_eq!(tile.step(t + LOOKS, g, 1.0), Next::End, "{g:?}");
        }
        let mut tile = Tile::new();
        tile.hover(7, BUTTON, t);
        tile.leave();
        assert_eq!(tile.step(t + REST, look(AT), 1.0), Next::End);
    }

    #[test]
    fn it_goes_when_the_pointer_leaves_both() {
        let t = Instant::now() + REST;
        let (mut tile, p) = opened(t - REST);
        for at in [AT, (307, 220)] { assert_eq!(tile.step(t + 10 * GRACE, look(at), 1.0), Next::Wait(NEAR), "{at:?}"); }
        for at in [(p.sheet.x + 5, p.sheet.y + 5), (p.sheet.x + 230, p.sheet.y + 180)] { assert_eq!(tile.step(t + 10 * GRACE, look(at), 1.0), Next::Wait(LOOKS), "{at:?}"); }
        let (late, away, sub) = (t + 11 * GRACE, (900, 700), (p.sub.x + 60, p.sub.y + 60));
        assert_eq!(tile.step(late, look(away), 1.0), Next::Wait(NEAR), "a short way out is forgiven");
        assert_eq!(tile.step(late + GRACE / 2, look(AT), 1.0), Next::Wait(NEAR));
        tile.sub = true;
        for n in 0..5 { assert_eq!(tile.step(late + n * GRACE, look(sub), 1.0), Next::Wait(LOOKS)); }
        tile.sub = false; // closed: that place is outside
        assert_eq!(tile.step(late + 6 * GRACE, look(sub), 1.0), Next::Wait(NEAR));
        assert_eq!(tile.step(late + 7 * GRACE, look(sub), 1.0), Next::Fade);
        assert!(matches!(tile.step(late + 7 * GRACE, look(sub), 1.0), Next::Wait(_)));
        assert_eq!(tile.step(late + 8 * GRACE, look(sub), 1.0), Next::Hide);
        assert_eq!(tile.step(late + 8 * GRACE, look(sub), 1.0), Next::End);
    }

    #[test]
    fn a_press_on_the_button_keeps_it_away_until_the_pointer_left() {
        let t = Instant::now() + REST;
        let press = |at| Glance { down: true, ..look(at) };
        let (mut tile, p) = opened(t - REST);
        assert_eq!(tile.step(t, press((p.sheet.x + 40, p.sheet.y + 50)), 1.0), Next::Wait(LOOKS), "a press on the sheet is for the page");
        assert_eq!(tile.step(t, press(AT), 1.0), Next::Fade);
        assert_eq!(tile.step(t + FADE, look(AT), 1.0), Next::Hide);
        tile.runs = false;
        assert!(!tile.hover(7, BUTTON, t + GRACE), "still the same visit");
        tile.leave();
        assert!(tile.hover(7, BUTTON, t + GRACE));
        let (mut other, _) = opened(t - REST);
        assert_eq!(other.step(t, press((900, 700)), 1.0), Next::Fade, "a press elsewhere");
        assert_eq!(other.shut, None);
    }

    #[test]
    fn a_window_that_goes_takes_its_panel_along() {
        let t = Instant::now() + REST;
        let (mut tile, _) = opened(t - REST);
        assert_eq!(tile.step(t, Glance { there: false, ..look(AT) }, 1.0), Next::Fade);
        let (mut tile, _) = opened(t - REST);
        tile.done(t);
        assert_eq!(tile.step(t + FADE, look(AT), 1.0), Next::Hide);
        let (mut tile, _) = opened(t - REST);
        assert!(!tile.hover(8, r(600, 300, 14, 14), t));
        assert_eq!((tile.stage, tile.on), (Stage::Fading(t), Some((7, BUTTON))), "first this one goes");
        let mut none = Tile::new();
        none.stage = Stage::Here { out: None };
        none.opened(None);
        assert_eq!(none.stage, Stage::Gone, "no window: nothing is on show");
    }
}
