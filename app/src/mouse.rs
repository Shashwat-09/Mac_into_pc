//! Lets the mouse through the empty parts of the two bars, slides the dock away, hides both for full-screen windows,
//! and tells the pages what a window that never has the focus cannot see: the mouse leaving it, a click elsewhere, Esc.
use crate::{native::{self, Word}, settings::DockHide, state::{self, AppState}, windows_ui};
use serde::Deserialize;
use std::{sync::atomic::{AtomicBool, Ordering::SeqCst}, time::{Duration, Instant}};
use tauri::{AppHandle, Emitter, Manager};
use vt_win::Rect;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VIRTUAL_KEY, VK_ESCAPE, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

/// In css px of the window that sent it.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct CssRect { pub x: f64, pub y: f64, pub w: f64, pub h: f64 }

/// One bar: where it is on the screen and where it takes the mouse (`None` = it has not said yet).
#[derive(Clone)]
pub struct Bar { pub label: &'static str, pub place: Rect, pub hot: Option<Vec<CssRect>> }

/// Shared with the commands. Menu bar first, then the dock. `plate`: what one sees of the dock at rest, also while it is away.
pub struct Mouse { pub bars: [Bar; 2], pub dock_shown: bool, pub plate: Option<CssRect> }
impl Default for Mouse {
    fn default() -> Self {
        let none = Rect { x: 0, y: 0, w: 0, h: 0 };
        Mouse { bars: ["menubar", "dock"].map(|label| Bar { label, place: none, hot: None }), dock_shown: true, plate: None }
    }
}

/// `x`, `y` in physical px from the top left corner of the window.
fn hit(rects: &[CssRect], scale: f64, x: i32, y: i32) -> bool {
    let (x, y) = (x as f64, y as f64);
    rects.iter().any(|r| x >= r.x * scale && x < (r.x + r.w) * scale && y >= r.y * scale && y < (r.y + r.h) * scale)
}

fn within(r: &Rect, x: i32, y: i32) -> bool { x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h }

/// Is the mouse on something of this bar? Everywhere else its window lets clicks through, however high it is.
fn takes(b: &Bar, scale: f64, cursor: Option<(i32, i32)>) -> bool {
    cursor.is_some_and(|(x, y)| within(&b.place, x, y) && b.hot.as_ref().is_some_and(|h| hit(h, scale, x - b.place.x, y - b.place.y)))
}

/// The mouse in physical px, or None when Windows cannot say (a locked or secure desktop): that counts as nowhere.
fn cursor() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.ok()?;
    Some(vt_win::cursor())
}

/// Within about 80 css px of a hot rect of a bar, or of the bottom edge of the monitor.
fn near(cursor: Option<(i32, i32)>, bars: &[Bar], scale: f64, monitor: Rect) -> bool {
    let Some((x, y)) = cursor else { return false };
    let (fx, fy, reach) = (x as f64, y as f64, 80.0 * scale);
    let edge = x >= monitor.x && x < monitor.x + monitor.w && fy >= (monitor.y + monitor.h) as f64 - reach;
    edge || bars.iter().any(|b| {
        b.hot.iter().flatten().any(|r| {
            let (l, t) = (b.place.x as f64 + r.x * scale, b.place.y as f64 + r.y * scale);
            fx >= l - reach && fx < l + r.w * scale + reach && fy >= t - reach && fy < t + r.h * scale + reach
        })
    })
}

/// Milliseconds until the next look: quick only while something is open or dragged, or the mouse moves close by.
fn next_look(busy: bool, moved: bool, near: bool) -> u64 { if busy || (moved && near) { 12 } else { 60 } }

/// When the dock is away. `step` says what to do: slide in, slide out, or nothing.
struct Slide { shown: bool, called: bool, left: Option<Instant> }
impl Slide {
    const STAY: Duration = Duration::from_millis(400);
    fn step(&mut self, now: Instant, wants_away: bool, at_edge: bool, on_dock: bool) -> Option<bool> {
        let before = self.shown;
        if !wants_away {
            (self.shown, self.called, self.left) = (true, false, None);
        } else if at_edge {
            (self.shown, self.called, self.left) = (true, true, None);
        } else if self.shown && on_dock {
            (self.called, self.left) = (true, None); // never slides away from under the mouse
        } else if self.shown && (!self.called || now.duration_since(*self.left.get_or_insert(now)) >= Self::STAY) {
            (self.shown, self.called, self.left) = (false, false, None);
        }
        (before != self.shown).then_some(self.shown)
    }
}

/// Is the dock to be away? In Mission Control nothing lies over its place, so a maximized window does not count there.
fn away(mode: DockHide, maximized: bool, mission: bool) -> bool {
    match mode {
        DockHide::Never => false,
        DockHide::Maximized => maximized && !mission,
        DockHide::Always => true,
    }
}

/// Left, right and middle button, then Esc.
const KEYS: [VIRTUAL_KEY; 4] = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_ESCAPE];

/// One reading of a key: down now, and pressed since the reading before (so that a quick click between two looks counts).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Key { down: bool, tapped: bool }

/// The only place that reads these keys: every reading clears the "pressed since" bit.
fn read_keys() -> [Key; 4] {
    KEYS.map(|k| {
        let s = unsafe { GetAsyncKeyState(k.0 as i32) } as u16;
        Key { down: s & 0x8000 != 0, tapped: s & 1 != 0 }
    })
}

/// When the dock has a popup open (or a drag runs), a press outside it, or Esc, closes it. Only looks, never swallows.
#[derive(Default)]
struct Dismiss { armed: bool, was_down: [bool; 4] }
impl Dismiss {
    /// `open`: the dock sent more than one hot rect. `on_dock`: the mouse is on one of them. True = tell the dock, once.
    fn step(&mut self, open: bool, keys: [Key; 4], on_dock: bool) -> bool {
        let fresh = !self.armed; // what happened before the popup opened is not an answer to it
        let mut close = false;
        for (i, k) in keys.iter().enumerate() {
            let pressed = (k.down && !self.was_down[i]) || (k.tapped && !k.down && !self.was_down[i]);
            let outside = i == 3 || !on_dock;
            close |= open && !fresh && pressed && outside;
            self.was_down[i] = k.down;
        }
        self.armed = open;
        close
    }
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    crate::background::aside(move || {
        let mut s = Looks {
            slide: Slide { shown: true, called: false, left: None },
            through: [None; 2],
            on: [false; 2],
            dismiss: Dismiss::default(),
            bars_shown: true,
            looked: Instant::now(),
            last: None,
            behind: crate::lens::Behind::default(),
        };
        loop {
            // One bad moment in Windows must not leave the bars deaf for good.
            let wait = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| turn(&app, &mut s))).unwrap_or(500);
            std::thread::sleep(Duration::from_millis(wait));
        }
    });
}

/// What the mouse thread remembers between two looks.
struct Looks {
    slide: Slide,
    /// What each bar was last told: let the mouse through or not.
    through: [Option<bool>; 2],
    /// The mouse was on the bar's hot rects.
    on: [bool; 2],
    dismiss: Dismiss,
    bars_shown: bool,
    looked: Instant,
    /// Where the mouse was at the last look.
    last: Option<(i32, i32)>,
    /// Whether a window lies behind the dock.
    behind: crate::lens::Behind,
}

/// Only a full-screen window on the primary monitor, where the bars are, sends them away.
pub fn bars_fit() -> bool { !(vt_win::fullscreen_in_front() && crate::background::front_on_primary()) }

/// Where a bar takes the mouse, in css px from the corner of its place (`Word::Place`), and of the dock its plate at rest. The first rect of the
/// dock is what is always there; more of them mean that something is open, which then keeps the dock and closes with `Word::Dismiss`. The
/// command `hot_rects` does the same for a page. A window drawn here lets the mouse through by itself where it is empty.
#[allow(dead_code)] // until the first bar is drawn here
pub fn hot(app: &AppHandle, label: &str, rects: Vec<CssRect>, plate: Option<CssRect>) {
    let (first, shown) = {
        let st = app.state::<AppState>();
        let mut mouse = state::lock(&st.mouse);
        let shown = mouse.dock_shown;
        let Some(bar) = mouse.bars.iter_mut().find(|b| b.label == label) else { return };
        let first = bar.hot.replace(rects).is_none();
        mouse.plate = plate.or(mouse.plate);
        (first, shown)
    };
    if first && label == "dock" && !shown { native::tell("dock", Word::Slide(false)); } // it went before anybody listened
}

/// To the part itself, or to its page.
fn say(app: &AppHandle, label: &str, word: Word, event: &str) { if !native::tell(label, word) { let _ = app.emit_to(label, event, ()); } }

/// The window of a bar is gone and a new one comes: that was told nothing yet, and its page has not said where it takes the mouse.
pub fn forget(app: &AppHandle, label: &str) {
    for b in state::lock(&app.state::<AppState>().mouse).bars.iter_mut().filter(|b| b.label == label) { b.hot = None; }
    ANEW.store(true, SeqCst);
}
static ANEW: AtomicBool = AtomicBool::new(false);

/// One look at the mouse. Returns how long to wait for the next one, in ms.
fn turn(app: &AppHandle, s: &mut Looks) -> u64 {
    let st = app.state::<AppState>();
    if ANEW.swap(false, SeqCst) { (s.through, s.on) = ([None; 2], [false; 2]); s.behind.forget(); }
    if s.looked.elapsed() >= Duration::from_millis(300) {
        s.looked = Instant::now();
        let show = bars_fit();
        if show != s.bars_shown {
            s.bars_shown = show;
            if !show { say(app, "dock", Word::Dismiss, "dismiss"); } // no menu, card or drag outlives a full-screen window
            windows_ui::show_bars(app, show);
        }
        if show && s.slide.shown { s.behind.look(app); }
    }
    let keys = read_keys();
    if !s.bars_shown {
        s.dismiss.step(false, keys, false);
        return 150;
    }

    let cursor = cursor();
    let moved = cursor != s.last;
    s.last = cursor;
    let (monitor, scale) = *state::lock(&st.monitor);
    let mode = state::lock(&st.settings).dock_hide;
    let bars = state::lock(&st.mouse).bars.clone();
    let held = keys[0].down || keys[1].down;
    let on = |b: &Bar| takes(b, scale, cursor);

    let wants_away = away(mode, st.maximized.load(SeqCst), crate::mission::on_screen());
    let at_edge = cursor.is_some_and(|(x, y)| within(&monitor, x, y) && y >= monitor.y + monitor.h - 2 && !native::corner::keeps(x, y));
    // An open menu, note or stack keeps the dock: "Undo" must not slide away while the mouse is still on its way to it.
    let popup = bars[1].hot.as_ref().is_some_and(|h| h.len() > 1);
    if let Some(show) = s.slide.step(Instant::now(), wants_away, at_edge && !held, popup || on(&bars[1])) {
        state::lock(&st.mouse).dock_shown = show;
        if show { s.behind.look(app); } // its glass comes up with it
        native::tell("dock", Word::Slide(show));
        let _ = app.emit("dock-show", show);
    }

    if s.dismiss.step(popup, keys, on(&bars[1])) { say(app, "dock", Word::Dismiss, "dismiss"); }

    for (i, bar) in bars.iter().enumerate() {
        let now_on = on(bar) && (i == 0 || s.slide.shown);
        if s.on[i] && !now_on { say(app, bar.label, Word::Out, "pointer-out"); }
        s.on[i] = now_on;
        if native::has(bar.label) { continue; } // Windows itself lets the mouse through where nothing is drawn
        let pass = !now_on;
        // A drag that began on the bar stays with it until the button is up.
        if s.through[i] == Some(pass) || (pass && held && s.through[i] == Some(false)) { continue; }
        if let Some(w) = app.get_webview_window(bar.label) {
            if w.set_ignore_cursor_events(pass).is_ok() { s.through[i] = Some(pass); }
        }
    }
    next_look(popup, moved, near(cursor, &bars, scale, monitor))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hot_rects_are_css_px_times_the_scale() {
        let r = [CssRect { x: 100.0, y: 10.0, w: 50.0, h: 20.0 }]; // 150..225 x 15..45 on the screen
        for (x, y, inside) in [(150, 15, true), (224, 44, true), (149, 15, false), (225, 15, false), (150, 14, false), (150, 45, false), (100, 10, false)] {
            assert_eq!(hit(&r, 1.5, x, y), inside, "{x},{y}");
        }
        assert!(!hit(&[], 1.5, 0, 0));
        assert!(hit(&[r[0], CssRect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 }], 1.5, 0, 0), "any of them will do");
    }

    /// What dock.html sent with a fan of nine files open, in a window of 1408 x 760: the plate, then the pictures and names of the fan from below.
    const FAN: [[i32; 4]; 29] = [
        [387, 670, 635, 90], [884, 603, 73, 73], [744, 623, 150, 29], [886, 539, 74, 74], [776, 557, 120, 30], [889, 474, 75, 76], [805, 491, 95, 31], [893, 409, 77, 77],
        [831, 426, 74, 32], [760, 420, 74, 31], [899, 345, 79, 78], [810, 357, 102, 36], [907, 280, 79, 80], [835, 292, 86, 36], [754, 281, 86, 36], [915, 215, 82, 81],
        [861, 229, 70, 35], [797, 218, 69, 35], [926, 151, 82, 82], [872, 163, 70, 36], [807, 151, 70, 36], [938, 86, 83, 84], [901, 100, 54, 34], [853, 90, 54, 34],
        [804, 80, 55, 34], [951, 21, 85, 85], [916, 35, 54, 35], [870, 24, 53, 35], [823, 13, 53, 35],
    ];

    #[test]
    fn clicks_beside_the_dock_and_beside_an_open_fan_go_to_the_window_below() {
        let rects: Vec<CssRect> = FAN.iter().map(|r| r.map(f64::from)).map(|[x, y, w, h]| CssRect { x, y, w, h }).collect();
        for scale in [1.0, 1.25, 1.5] {
            // The lowest 760 css px of a screen of 1408 x 881 css px.
            let px = |css: f64| (css * scale) as i32;
            let place = Rect { x: 0, y: px(121.0), w: px(1408.0), h: px(760.0) };
            let closed = Bar { label: "dock", place, hot: Some(rects[..1].to_vec()) };
            let open = Bar { label: "dock", place, hot: Some(rects.clone()) };
            let new = Bar { label: "dock", place, hot: None };
            for (x, y, on_closed, on_open) in [
                (700.0, 720.0, true, true),    // an icon
                (920.0, 640.0, false, true),   // the lowest picture of the fan
                (800.0, 638.0, false, true),   // its name
                (990.0, 60.0, false, true),    // "More in Finder", at the top
                (850.0, 30.0, false, true),    // the far end of its name
                (640.0, 200.0, false, false),  // left of the fan
                (700.0, 638.0, false, false),  // left of the lowest name
                (800.0, 605.0, false, false),  // between two names
                (780.0, 40.0, false, false),   // left of the highest name
                (1100.0, 300.0, false, false), // right of the fan
                (860.0, 5.0, false, false),    // above it, still in the window
                (300.0, 740.0, false, false),  // left of the plate, at the bottom
                (850.0, -10.0, false, false),  // above the window
            ] {
                let at = Some((px(x), place.y + px(y)));
                assert_eq!(takes(&closed, scale, at), on_closed, "closed, {scale}: {x},{y}");
                assert_eq!(takes(&open, scale, at), on_open, "open, {scale}: {x},{y}");
                assert!(!takes(&new, scale, at), "a page that has said nothing yet takes nothing");
            }
            assert!(!takes(&open, scale, None), "no mouse");
        }
    }

    #[test]
    fn the_dock_comes_back_at_the_edge_and_leaves_400_ms_after_the_mouse() {
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        let mut s = Slide { shown: true, called: false, left: None };
        assert_eq!(s.step(at(0), false, false, false), None);
        assert_eq!(s.step(at(1), true, false, false), Some(false), "a window was maximized");
        assert_eq!(s.step(at(2), true, false, true), None, "a hidden dock does not come back for its own rects");
        assert_eq!(s.step(at(3), true, true, false), Some(true));
        assert_eq!(s.step(at(500), true, false, true), None);
        assert_eq!(s.step(at(600), true, false, false), None);
        assert_eq!(s.step(at(900), true, false, true), None, "back in time");
        assert_eq!(s.step(at(1000), true, false, false), None);
        assert_eq!(s.step(at(1399), true, false, false), None);
        assert_eq!(s.step(at(1400), true, false, false), Some(false));
        assert_eq!(s.step(at(1500), false, false, false), Some(true), "the window is no longer maximized");
    }

    #[test]
    fn in_mission_control_the_dock_shows_over_a_maximized_window() {
        let t = Instant::now();
        for (mode, maximized, shown) in [
            (DockHide::Never, false, [true, true, true]), (DockHide::Never, true, [true, true, true]),
            (DockHide::Maximized, false, [true, true, true]), (DockHide::Maximized, true, [false, true, false]),
            (DockHide::Always, false, [false, false, false]), (DockHide::Always, true, [false, false, false]),
        ] {
            let mut s = Slide { shown: true, called: false, left: None };
            // Before, during and after, a look of the mouse thread for each.
            let seen = [false, true, false].map(|mission| { s.step(t, away(mode, maximized, mission), false, false); s.shown });
            assert_eq!(seen, shown, "{mode:?}, maximized: {maximized}");
        }
        // The mouse is on the dock when Mission Control closes: it goes 400 ms after the mouse, as always.
        let mut s = Slide { shown: true, called: false, left: None };
        assert_eq!(s.step(t, away(DockHide::Maximized, true, false), false, true), None);
        assert_eq!(s.step(t, true, false, false), None);
        assert_eq!(s.step(t + Slide::STAY, true, false, false), Some(false));
    }

    #[test]
    fn at_rest_the_mouse_thread_wakes_up_about_17_times_a_second() {
        let screen = Rect { x: 0, y: 0, w: 1920, h: 1080 };
        let dock = Bar { label: "dock", place: Rect { x: 0, y: 390, w: 1920, h: 690 }, hot: Some(vec![CssRect { x: 400.0, y: 360.0, w: 480.0, h: 100.0 }]) };
        let bars = [Bar { label: "menubar", place: Rect { h: 45, ..screen }, hot: Some(vec![CssRect { x: 0.0, y: 0.0, w: 1280.0, h: 30.0 }]) }, dock];
        let second = |path: &dyn Fn(u64) -> Option<(i32, i32)>, busy: bool| {
            let (mut t, mut wakes, mut last) = (0, 0, path(0));
            while t < 1000 {
                let now = path(t);
                t += next_look(busy, now != last, near(now, &bars, 1.5, screen));
                last = now;
                wakes += 1;
            }
            wakes
        };
        assert!(second(&|_| Some((960, 600)), false) <= 17, "still, far from everything");
        assert!(second(&|_| Some((900, 1000)), false) <= 17, "still, right on the dock");
        assert!(second(&|_| None, false) <= 17, "no cursor: nowhere");
        assert!(second(&|t| Some((900 + t as i32, 1000)), false) >= 80, "moving over the dock");
        assert!(second(&|t| Some((t as i32, 600)), false) <= 17, "moving far from the bars");
        assert!(second(&|_| Some((960, 600)), true) >= 80, "a popup is open");
        assert!(near(Some((10, 1079 - 100)), &bars, 1.5, screen), "close to the bottom edge");
        assert!(near(Some((960, 160)), &bars, 1.5, screen) && !near(Some((960, 300)), &bars, 1.5, screen), "80 css px around the menu bar");
    }

    const UP: Key = Key { down: false, tapped: false };
    const DOWN: Key = Key { down: true, tapped: true };
    const HELD: Key = Key { down: true, tapped: false };
    const QUICK: Key = Key { down: false, tapped: true };
    fn left(k: Key) -> [Key; 4] { [k, UP, UP, UP] }
    fn esc(k: Key) -> [Key; 4] { [UP, UP, UP, k] }

    #[test]
    fn a_popup_closes_once_for_a_click_outside() {
        let mut d = Dismiss::default();
        assert!(!d.step(true, left(QUICK), false), "an old click from before the popup opened");
        assert!(d.step(true, left(DOWN), false));
        assert!(!d.step(true, left(HELD), false), "still the same press");
        assert!(!d.step(true, left(UP), false));
        assert!(d.step(true, left(QUICK), false), "a click between two looks");
        assert!(d.step(true, [UP, UP, DOWN, UP], false), "middle button");
    }

    #[test]
    fn a_click_on_the_popup_or_without_a_popup_closes_nothing() {
        let mut d = Dismiss::default();
        d.step(true, left(UP), true);
        assert!(!d.step(true, left(DOWN), true), "on the popup");
        let mut d = Dismiss::default();
        d.step(false, left(UP), false);
        assert!(!d.step(false, left(DOWN), false), "one rect only");
        assert!(!d.step(false, esc(DOWN), false));
    }

    #[test]
    fn esc_closes_once_per_press_wherever_the_mouse_is() {
        let mut d = Dismiss::default();
        d.step(true, esc(UP), true);
        assert!(d.step(true, esc(DOWN), true));
        assert!(!d.step(true, esc(DOWN), true), "held down, repeating");
        assert!(!d.step(true, esc(UP), true));
        assert!(d.step(true, esc(DOWN), true));
    }
}
