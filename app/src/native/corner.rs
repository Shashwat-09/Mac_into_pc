//! The lower right corner of the screen, as the end of the taskbar of Windows: a click shows the desktop, the next one brings the windows back.
//!
//! What takes the mouse is a bare window on the thread that Tauri has for windows anyway; nothing is ever drawn in it, so at rest it costs no thread,
//! no timer and no picture. The line and the hint are a sheet of the kit that lives only while the mouse is there.
//!
//! While the dock shows it is a strip as high as the place of the dock. While that is away it is only a small square in the very corner: a mouse that is
//! thrown there hits it, and of a maximized window below it takes no more than the end of the last arrow of a scroll bar.
use std::{cell::RefCell, sync::{atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst}, Mutex}};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};
use vt_draw::{menu::{self, Item}, now, render, Align, Canvas, Colour, Face, Font, Input, Look2, Sheet, R};
use vt_win::Rect;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetStockObject, BLACK_BRUSH, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT}, WindowsAndMessaging::*};

use super::{hear, hud::{asked, glass, moves::{Move, USUAL}}};
use crate::{background::{aside, guard}, menus, mouse, settings::{self, Skin, Theme}, state::{lock, log, AppState}, windows_ui::{self, px}};

/// Css px. LEAST: so high when no space is kept free under the windows. SMALL: the square.
const WIDE: f64 = 12.;
const LEAST: f64 = 48.;
const SMALL: f64 = 8.;
const HINT: &str = "Show Desktop";
const SWITCH: &str = "Show Desktop Corner";
/// So long the mouse has to rest.
const REST: f64 = 500.;

// ---------- whether it is there, and where ----------
/// `place`: of the whole strip, and the scale. `launchpad`: its window, while it may be open. `dock`: the dock is not away. `large`: the strip, not the square.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Here { place: Option<(Rect, f64)>, wanted: bool, bars: bool, dock: bool, mission: bool, launchpad: isize, large: bool }
static HERE: Mutex<Here> = Mutex::new(Here { place: None, wanted: false, bars: false, dock: true, mission: false, launchpad: 0, large: true });
static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// The mouse is on it: then it does not shrink under it when the dock goes.
static INSIDE: AtomicBool = AtomicBool::new(false);

impl Here {
    fn turn(&mut self, inside: bool) { self.large = self.dock || (self.large && inside); }
    /// Where it takes the mouse now.
    fn area(&self, launchpad: bool) -> Option<Rect> {
        let (r, k) = self.place.filter(|_| self.wanted && self.bars && !self.mission && !launchpad)?;
        if self.large { return Some(r); }
        let side = px(SMALL, k);
        Some(Rect { x: r.x + r.w - side, y: r.y + r.h - side, w: side, h: side })
    }
    /// 0 is no window, and one that died is not seen either.
    fn launchpad_up(&self) -> bool { unsafe { IsWindowVisible(HWND(self.launchpad as _)) }.as_bool() }
}
/// The mouse is on the square: it wants the desktop there, not the dock, which else comes for it at the lower edge.
pub fn keeps(x: i32, y: i32) -> bool {
    let now = *lock(&HERE);
    WINDOW.load(SeqCst) != 0 && !now.large && now.area(now.launchpad_up()).is_some_and(|r| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)
}
/// The strip on this screen: as high as the space under the work area, which is the place of the dock.
fn strip(m: Rect, work: Rect, k: f64) -> Rect {
    let under = m.y + m.h - (work.y + work.h);
    let (w, h) = (px(WIDE, k), under.max(px(LEAST, k)).min(m.h / 4));
    Rect { x: m.x + m.w - w, y: m.y + m.h - h, w, h }
}
fn change(f: impl FnOnce(&mut Here)) {
    let now = { let mut h = lock(&HERE); f(&mut h); h.turn(INSIDE.load(SeqCst)); *h };
    fit(now);
}
fn fit(now: Here) {
    let h = HWND(WINDOW.load(SeqCst) as _);
    if h.is_invalid() { return; }
    let how = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS;
    // Right under the dock, which is always on top, also while it is away: what opens over that lies over this too.
    let top = |d: &HWND| unsafe { GetWindowLongPtrW(*d, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 != 0;
    let done = match now.area(now.launchpad_up()) {
        Some(r) => unsafe { SetWindowPos(h, Some(super::window("dock").filter(top).unwrap_or(HWND_TOPMOST)), r.x, r.y, r.w, r.h, how | SWP_SHOWWINDOW) },
        None => unsafe { SetWindowPos(h, None, 0, 0, 0, 0, how | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_HIDEWINDOW) },
    };
    if let Err(e) = done { log(&format!("the corner for the desktop could not be placed: {e}")); }
}

/// The bars were placed on this screen; `bottom`: where the dock ends. Above a taskbar of Windows, which has such a corner itself, there is none of ours.
pub fn place(m: Rect, work: Rect, bottom: i32, k: f64) { change(|h| h.place = (bottom == m.y + m.h).then(|| (strip(m, work, k), k))); }
/// False while a window fills the screen.
pub fn bars(show: bool) { change(|h| h.bars = show); }
pub fn launchpad_gone() { change(|h| h.launchpad = 0); }

pub fn start(app: &AppHandle) {
    let ours = app.clone();
    let made = app.run_on_main_thread(move || {
        let act = { let app = ours.clone(); move |what| does(&app, what) };
        let tones = { let app = ours.clone(); move || Tones::of(&app) };
        match window(Strip { inside: false, pressed: false, show: None, act: Box::new(act), tones: Box::new(tones), track: true }) {
            Ok(h) => WINDOW.store(h.0 as isize, SeqCst),
            Err(e) => return log(&format!("there is no corner for the desktop: {e}")),
        }
        aside(move || {
            let st = ours.state::<AppState>();
            let (wanted, dock, bars) = (lock(&st.settings).desktop_corner, lock(&st.mouse).dock_shown, mouse::bars_fit());
            change(|h| (h.wanted, h.dock, h.bars) = (wanted, dock, bars));
            windows_ui::place_bars(&ours); // says where
        });
    });
    if let Err(e) = made { log(&format!("there is no corner for the desktop: {e}")); }
    hear(app, "dock-show", |p| change(|h| h.dock = p == "true"));
    let read = |p: &str, key: &str| serde_json::from_str::<Value>(p).ok()?[key].as_bool();
    hear(app, "settings-changed", move |p| if let Some(on) = read(p, "desktop_corner") { change(|h| h.wanted = on); });
    hear(app, "mission-changed", move |p| if let Some(on) = read(p, "open") { change(|h| h.mission = on); });
    let ours = app.clone();
    // Its window is asked for on another thread: the one of the windows answers.
    hear(app, "launchpad-open", move |_| { let app = ours.clone(); aside(move || { let h = app.get_webview_window("launchpad").as_ref().and_then(windows_ui::hwnd).map_or(0, |h| h.0 as isize); change(|x| x.launchpad = h); }); });
}

// ---------- what the mouse does there ----------
#[derive(Clone, Copy, Debug, PartialEq)]
enum What { Desktop, Menu(i32, i32) }
struct Strip { inside: bool, pressed: bool, show: Option<Sheet<Say>>, act: Box<dyn Fn(What)>, tones: Box<dyn Fn() -> Tones>, /** false in tests, where the mouse is somewhere else */ track: bool }
thread_local! { static STRIP: RefCell<Option<Strip>> = const { RefCell::new(None) }; }

fn window(s: Strip) -> windows::core::Result<HWND> { unsafe {
    vt_win::upright::stay_up();
    let (i, class) = (GetModuleHandleW(None)?, w!("MacIntoPcCorner"));
    RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(told), hInstance: i.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW)?, hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0), ..Default::default() });
    let ex = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    let h = CreateWindowExW(ex, class, w!("Show Desktop"), WS_POPUP, 0, 0, 1, 1, None, None, Some(i.into()), None)?;
    // The least that still takes the mouse. Nobody sees it.
    SetLayeredWindowAttributes(h, COLORREF(0), 1, LWA_ALPHA)?;
    STRIP.with(|x| *x.borrow_mut() = Some(s));
    Ok(h)
} }
unsafe extern "system" fn told(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize), // a click works, the keyboard stays where it is
        WM_WINDOWPOSCHANGING if l.0 != 0 => (*(l.0 as *mut WINDOWPOS)).flags |= SWP_NOACTIVATE,
        // It went away under the mouse: then nobody says that the mouse has left.
        WM_WINDOWPOSCHANGED if l.0 != 0 && (*(l.0 as *const WINDOWPOS)).flags.contains(SWP_HIDEWINDOW) => feel(h, WM_MOUSELEAVE, l),
        WM_MOUSEMOVE | WM_MOUSELEAVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP => { feel(h, m, l); return LRESULT(0); }
        _ => {}
    }
    DefWindowProcW(h, m, w, l)
}
/// A panic must not go through Windows.
fn feel(h: HWND, m: u32, l: LPARAM) { guard(|| STRIP.with(|s| if let Ok(mut s) = s.try_borrow_mut() { if let Some(s) = s.as_mut() { s.feel(h, m, l); } })); }

impl Strip {
    fn feel(&mut self, h: HWND, m: u32, l: LPARAM) {
        match m {
            WM_MOUSEMOVE if !self.inside => {
                self.inside = true;
                INSIDE.store(true, SeqCst);
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                if self.track { let _ = unsafe { TrackMouseEvent(&mut t) }; }
                let place = lock(&HERE).place;
                if let Some((r, k)) = place { self.show = Show::open(r, k, (self.tones)()).map_err(|e| log(&e)).ok(); }
            }
            WM_MOUSELEAVE => {
                (self.inside, self.pressed) = (false, false);
                self.say(Say::Go);
                self.show = None;
                if INSIDE.swap(false, SeqCst) { change(|_| {}); } // the dock may have gone meanwhile
            }
            WM_LBUTTONDOWN => { self.pressed = true; self.say(Say::Hush); }
            WM_LBUTTONUP if std::mem::take(&mut self.pressed) => (self.act)(What::Desktop),
            WM_RBUTTONUP => {
                let mut r = RECT::default();
                if unsafe { GetWindowRect(h, &mut r) }.is_ok() { self.say(Say::Hush); (self.act)(What::Menu(r.left + i32::from(l.0 as i16), r.top)); }
            }
            _ => {}
        }
    }
    fn say(&self, s: Say) { if let Some(show) = &self.show { show.send(s); } }
}

fn does(app: &AppHandle, what: What) {
    if app.state::<AppState>().safe { return; }
    let app = app.clone();
    aside(move || match what {
        What::Desktop => {
            for l in ["panel", "search", "apps"] { windows_ui::hide(&app, l); }
            vt_win::show_desktop();
        }
        What::Menu(x, y) => {
            let about = Rect { x: x - 200, y: y - 60, w: 200, h: 60 };
            let style = menu::Style { dark: dark(&app), ..glass::menu_style(&app, about) };
            let off = move |id| if id == Some(1) { aside(move || if let Err(e) = settings::change(&app, |s| s.patched(&json!({ "desktop_corner": false }))) { menus::bar_says(&app, &e); }); };
            menu::open((x, y), menu::Anchor::Dock, vec![Item::new(SWITCH, 1).checked(true)], style, off).named(HINT);
        }
    });
}

// ---------- the line and the hint ----------
fn dark(app: &AppHandle) -> bool {
    let st = app.state::<AppState>();
    let theme = lock(&st.settings).theme;
    match theme { Theme::Auto => lock(&st.look).dark, Theme::Dark => true, Theme::Light => false }
}
/// Of a name over the dock (`Names` in dock/row.rs).
#[derive(Clone, Copy, Debug)]
struct Tones { ground: Colour, ink: Colour, rim: Colour, forced: bool, still: bool }
impl Tones {
    fn new(dark: bool, solid: bool, forced: Option<asked::Forced>, still: bool) -> Tones {
        if let Some(f) = forced { return Tones { ground: f.canvas, ink: f.text, rim: f.text, forced: true, still }; }
        let (glass, flat, ink, rim) = if dark { (Colour::rgb(62, 62, 66), 0x2c2c2c, Colour::WHITE, Colour::WHITE.a(0.2)) } else { (Colour::rgb(243, 240, 240), 0xf7f7f7, Colour::hex(0x323234), Colour::WHITE.a(0.45)) };
        Tones { ground: if solid { Colour::hex(flat) } else { glass.a(0.78) }, ink, rim, forced: false, still }
    }
    fn of(app: &AppHandle) -> Tones {
        let solid = lock(&app.state::<AppState>().settings).skin == Skin::Solid || asked::opaque() || asked::contrast();
        Tones::new(dark(app), solid, asked::Forced::now(), asked::still())
    }
}
enum Say { Hint, Hush, Go, End }
/// high: of the strip, css px. wide: of the hint. quiet: a button was pressed, and nobody needs the hint any more.
struct Show { high: f32, wide: f32, tones: Tones, line: Move, hint: Move, quiet: bool }
const NAME: Font = Font::new(13., 500);
const TALL: f32 = 24.;
/// Between the hint and the edge of the screen, between it and the strip, and around it for its shadow.
const EDGE: f32 = 8.;
const GAP: f32 = 6.;
const ROOM: f32 = 14.;
impl Show {
    fn new(high: f32, k: f32, tones: Tones) -> Show {
        let mut wide = 0.;
        render(1., 1., k, |c| wide = c.measure(HINT, &NAME).ceil() + 22.);
        let mut s = Show { high, wide, tones, line: Move::at(0.), hint: Move::at(0.), quiet: false };
        s.line.go(1., now(), s.ms(120.), USUAL);
        s
    }
    fn size(&self) -> (f32, f32) { (ROOM + self.wide + EDGE, ROOM + TALL + GAP + self.high) }
    fn ms(&self, ms: f64) -> f64 { if self.tones.still { 0. } else { ms } }
    fn open(r: Rect, k: f64, tones: Tones) -> Result<Sheet<Say>, String> {
        const LOOK: Look2 = Look2 { title: "Mac_into_pc show desktop", topmost: true, through: true, focusable: false, class: "MacIntoPcCornerHint" };
        let show = Show::new((r.h as f64 / k) as f32, k as f32, tones);
        let (w, h) = show.size();
        let (w, h) = ((f64::from(w) * k).ceil() as i32, (f64::from(h) * k).round() as i32);
        let s = vt_draw::open(LOOK, move |_| show)?;
        s.place(r.x + r.w - w, r.y + r.h - h, w, h);
        s.show(true);
        s.after(REST, Say::Hint);
        Ok(s)
    }
    fn draw(&self, c: &mut Canvas, whole: R, now: f64) {
        let (line, hint) = (self.line.now(now), self.hint.now(now));
        let (right, low) = (whole.x + whole.w, whole.y + whole.h);
        if line > 0. {
            let tall = (self.high * 0.36).clamp(16., 28.);
            let r = c.snap(R::new(right - WIDE as f32 / 2. - 0.5, low - (self.high + tall) / 2., 1., tall));
            c.save();
            c.opacity(line);
            // On whatever lies there, light or dark.
            c.stroke_out(r, r.w / 2., 1., Colour::BLACK.a(0.2));
            c.fill(r, r.w / 2., if self.tones.forced { self.tones.ink } else { Colour::WHITE.a(0.92) });
            c.restore();
        }
        if hint > 0. {
            let r = c.snap(R::new(right - EDGE - self.wide, low - self.high - GAP - TALL, self.wide, TALL));
            c.save();
            c.opacity(hint);
            if !self.tones.forced { c.shadow(r, 12., 8., 2., Colour::BLACK.a(0.14)); c.stroke_out(r, 12., 0.5, Colour::BLACK.a(0.12)); }
            c.fill(r, 12., self.tones.ground);
            c.stroke(r, 12., if self.tones.forced { 1. } else { 0.5 }, self.tones.rim);
            c.text(HINT, &NAME, R::new(r.x + 11., r.y + 4., r.w - 11., 16.), self.tones.ink, Align::Left);
            c.restore();
        }
    }
}
impl Face for Show {
    type Msg = Say;
    fn paint(&mut self, c: &mut Canvas, now: f64) -> bool {
        let (w, h) = self.size();
        let k = c.scale();
        self.draw(c, R::new(0., 0., (w * k).ceil() / k, (h * k).round() / k), now);
        self.line.runs(now) || self.hint.runs(now)
    }
    fn input(&mut self, _: Input, _: &Sheet<Say>) {}
    fn told(&mut self, m: Say, s: &Sheet<Say>) {
        let (t, short) = (now(), self.ms(90.));
        match m {
            Say::Hint => if !self.quiet { self.hint.go(1., t, short, USUAL); },
            Say::Hush => { self.quiet = true; self.hint.go(0., t, short, USUAL); }
            Say::Go => { self.quiet = true; self.line.go(0., t, short, USUAL); self.hint.go(0., t, short, USUAL); s.after(short + 20., Say::End); }
            Say::End => return s.close(),
        }
        s.redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc::{channel, Receiver}, time::{Duration, Instant}};
    use windows::core::{BOOL, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
    use windows::Win32::System::{StationsAndDesktops::*, Threading::*};

    const M: Rect = Rect { x: 0, y: 0, w: 2560, h: 1600 };
    const K: f64 = 1.5;

    #[test]
    fn it_is_as_high_as_the_place_of_the_dock_and_reaches_the_very_corner() {
        let work = |x, bottom| Rect { x, y: 51, w: 2560 - x, h: bottom - 51 };
        assert_eq!(strip(M, work(0, 1480), K), Rect { x: 2542, y: 1480, w: 18, h: 120 }, "over the place of the dock");
        assert_eq!(strip(M, work(0, 1600), K), Rect { x: 2542, y: 1528, w: 18, h: 72 }, "the dock hides itself: the lowest 48 css px");
        assert_eq!(strip(M, work(120, 1600), K), Rect { x: 2542, y: 1528, w: 18, h: 72 }, "at a side");
        assert_eq!(strip(M, work(0, 1597), K).h, 72, "a line of a taskbar that hides itself");
        let second = Rect { x: -1920, y: 200, w: 1920, h: 1080 };
        assert_eq!(strip(second, Rect { h: 1000, ..second }, 1.), Rect { x: -12, y: 1200, w: 12, h: 80 });
    }

    #[test]
    fn without_the_dock_only_the_very_corner_is_left_of_it() {
        let whole = strip(M, Rect { h: 1480, ..M }, K);
        let mut here = Here { place: Some((whole, K)), wanted: true, bars: true, dock: true, mission: false, launchpad: 0, large: true };
        let mut step = |dock, inside| { here.dock = dock; here.turn(inside); here.area(false) };
        let small = Rect { x: 2548, y: 1588, w: 12, h: 12 };
        assert_eq!((step(true, false), step(false, false), step(true, false)), (Some(whole), Some(small), Some(whole)));
        assert_eq!((step(false, true), step(false, true), step(false, false)), (Some(whole), Some(whole), Some(small)), "it does not shrink under the mouse");
        assert_eq!((step(false, true), step(true, true)), (Some(small), Some(whole)), "nor does it grow because the mouse is there, only with the dock");
        for large in [true, false] {
            let all = Here { large, ..here };
            for not in [Here { place: None, ..all }, Here { wanted: false, ..all }, Here { bars: false, ..all }, Here { mission: true, ..all }] { assert_eq!(not.area(false), None, "{not:?}"); }
            assert_eq!(all.area(true), None, "Launchpad");
        }
        assert!([HINT, SWITCH].iter().all(|t| t.len() < 30));
    }

    /// CORNER: a folder; it gets the line and the hint, dark, light and solid, on a light and a dark ground.
    #[test]
    #[ignore = "pictures to look at"]
    fn pictures() {
        let dir = std::env::var("CORNER").unwrap();
        for (name, tones) in [("dark", Tones::new(true, false, None, true)), ("light", Tones::new(false, false, None, true)), ("solid", Tones::new(true, true, None, true))] {
            let mut s = Show::new(80., K as f32, tones);
            for (step, hint) in [("line", 0.), ("hint", 1.)] {
                s.hint = Move::at(hint);
                let (w, h) = s.size();
                let i = render(w * 2. + 20., h, K as f32, |c| {
                    c.gradient(R::new(0., 0., w * 2. + 20., h), 0., 90., &[(0., Colour::hex(0xf4f4f6)), (0.5, Colour::hex(0xd9dbe6)), (0.5, Colour::hex(0x2a2140)), (1., Colour::hex(0x101018))]);
                    s.draw(c, R::new(0., 0., w + 10., h), now());
                    s.draw(c, R::new(0., 0., w * 2. + 20., h), now());
                });
                i.save_png(format!("{dir}/corner-{name}-{step}.png")).unwrap();
            }
        }
    }

    // ---------- the real windows, on a desktop that nobody sees: the test starts itself there once more ----------
    const STAGE: &str = "MacIntoPcCornerTest";
    fn desktop_name() -> String {
        let mut name = [0u16; 128];
        let read = unsafe { GetThreadDesktop(GetCurrentThreadId()).and_then(|d| GetUserObjectInformationW(HANDLE(d.0), UOI_NAME, Some(name.as_mut_ptr().cast()), 256, None)) };
        read.map(|()| String::from_utf16_lossy(&name[..name.iter().position(|c| *c == 0).unwrap_or(0)])).unwrap_or_default()
    }
    fn log_of(desktop: &str) -> std::path::PathBuf { std::env::temp_dir().join(format!("{desktop}.txt")) }
    fn note(text: &str) { use std::io::Write; let _ = std::fs::OpenOptions::new().create(true).append(true).open(log_of(&desktop_name())).and_then(|mut f| writeln!(f, "{text}")); }

    #[test]
    fn the_corner_on_a_desktop_that_nobody_sees() {
        let desktop = format!("{STAGE}-{}", std::process::id());
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let name = wide(&desktop);
        let mut line = wide(&format!("\"{}\" native::corner::tests::part_corner --exact --ignored --nocapture", std::env::current_exe().unwrap().display()));
        let (ended, code) = unsafe {
            let d = CreateDesktopW(PCWSTR(name.as_ptr()), None, None, Default::default(), 0x01FF, None).unwrap();
            let start = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(name.as_ptr().cast_mut()), ..Default::default() };
            let mut p = PROCESS_INFORMATION::default();
            CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, false, CREATE_NO_WINDOW, None, None, &start, &mut p).unwrap();
            let ended = WaitForSingleObject(p.hProcess, 60_000) == WAIT_OBJECT_0;
            let mut code = 1;
            let _ = GetExitCodeProcess(p.hProcess, &mut code);
            if !ended { let _ = TerminateProcess(p.hProcess, 1); }
            let _ = (CloseHandle(p.hThread), CloseHandle(p.hProcess), CloseDesktop(d));
            (ended, code)
        };
        let said = std::fs::read_to_string(log_of(&desktop)).unwrap_or_default();
        let _ = std::fs::remove_file(log_of(&desktop));
        println!("{said}");
        assert!(ended && code == 0 && said.contains("to the end"), "ended {ended}, code {code}\n{said}");
    }

    /// Our windows that show: class and place.
    fn windows() -> Vec<(String, Rect)> {
        unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
            let (mut c, mut r) = ([0u16; 64], RECT::default());
            unsafe {
                if IsWindowVisible(h).as_bool() && GetWindowRect(h, &mut r).is_ok() {
                    let n = GetClassNameW(h, &mut c) as usize;
                    let class = String::from_utf16_lossy(&c[..n]);
                    if class.starts_with("MacIntoPc") { (*(l.0 as *mut Vec<(String, Rect)>)).push((class, Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top })); }
                }
            }
            true.into()
        }
        let mut all: Vec<(String, Rect)> = vec![];
        let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut all as isize)) };
        all
    }
    /// The loop of the thread of all windows, for so long.
    fn turn(ms: u64) {
        let (until, mut m) = (Instant::now() + Duration::from_millis(ms), MSG::default());
        while Instant::now() < until {
            while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() { unsafe { DispatchMessageW(&m); } }
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    /// Those that the kit has made for the line: they carry the name of its window class.
    fn threads() -> usize {
        #[repr(C)]
        struct Entry { size: u32, used: u32, id: u32, process: u32, base: i32, delta: i32, flags: u32 }
        #[link(name = "kernel32")]
        unsafe extern "system" { fn CreateToolhelp32Snapshot(what: u32, process: u32) -> isize; fn Thread32First(s: isize, e: *mut Entry) -> i32; fn Thread32Next(s: isize, e: *mut Entry) -> i32; }
        unsafe {
            let (s, mut e, mut n) = (CreateToolhelp32Snapshot(4, 0), Entry { size: size_of::<Entry>() as u32, used: 0, id: 0, process: 0, base: 0, delta: 0, flags: 0 }, 0);
            let mut more = Thread32First(s, &mut e);
            while more != 0 {
                if e.process == GetCurrentProcessId() {
                    if let Ok(t) = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, false, e.id) {
                        n += usize::from(GetThreadDescription(t).is_ok_and(|d| d.to_string().is_ok_and(|d| d == "MacIntoPcCornerHint")));
                        let _ = CloseHandle(t);
                    }
                }
                more = Thread32Next(s, &mut e);
            }
            let _ = CloseHandle(HANDLE(s as _));
            n
        }
    }

    /// A maximized window of another program, down to the lower edge: without a title, else it ends above the taskbar of Windows when that shows. Its title counts the clicks.
    struct Program { child: std::process::Child, h: HWND }
    impl std::ops::Drop for Program { fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); } }
    impl Program {
        fn start() -> Program {
            let mut me = std::process::Command::new(std::env::current_exe().unwrap());
            me.args(["--exact", "native::corner::tests::part_program", "--ignored"]).stdout(std::process::Stdio::null());
            let mut p = Program { child: me.spawn().unwrap(), h: HWND::default() }; // ends with this, also when its window never comes
            for _ in 0..500 {
                turn(10);
                if let Ok(h) = unsafe { FindWindowW(w!("CornerTestProgram"), None) } { if unsafe { IsZoomed(h) }.as_bool() { turn(150); p.h = h; return p; } }
            }
            panic!("the other program did not come");
        }
        fn clicks(&self) -> u32 { let mut t = [0u16; 16]; let n = unsafe { GetWindowTextW(self.h, &mut t) } as usize; String::from_utf16_lossy(&t[..n]).parse().unwrap() }
    }
    unsafe extern "system" fn program(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match m {
            WM_GETMINMAXINFO => { let (s, i) = (vt_win::primary_monitor().0, &mut *(l.0 as *mut MINMAXINFO)); (i.ptMaxPosition.x, i.ptMaxPosition.y, i.ptMaxSize.x, i.ptMaxSize.y) = (0, 0, s.w, s.h); return LRESULT(0); }
            WM_NCHITTEST => return LRESULT(HTCLIENT as isize),
            WM_LBUTTONUP => { let n = GetWindowLongPtrW(h, GWLP_USERDATA) + 1; SetWindowLongPtrW(h, GWLP_USERDATA, n); let _ = SetWindowTextW(h, &windows::core::HSTRING::from(n.to_string())); }
            _ => {}
        }
        DefWindowProcW(h, m, w, l)
    }
    #[test]
    #[ignore = "a part of another test"]
    fn part_program() {
        if !desktop_name().starts_with(STAGE) { return; }
        unsafe {
            let _ = windows::Win32::UI::HiDpi::SetThreadDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(program), lpszClassName: w!("CornerTestProgram"), ..Default::default() });
            let h = CreateWindowExW(Default::default(), w!("CornerTestProgram"), w!("0"), WS_POPUP, 100, 100, 600, 400, None, None, None, None).unwrap();
            let _ = ShowWindow(h, SW_SHOWMAXIMIZED);
        }
        turn(40_000);
    }

    #[test]
    #[ignore = "a part of another test"]
    fn part_corner() {
        if !desktop_name().starts_with(STAGE) { return; }
        std::panic::set_hook(Box::new(|p| note(&format!("FAILED {p}"))));
        vt_draw::on_fault(|f| note(&format!("FAILED {f}")));
        unsafe { let _ = windows::Win32::UI::HiDpi::SetThreadDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); }
        let (tx, orders): (_, Receiver<What>) = channel();
        let s = Strip { inside: false, pressed: false, show: None, act: Box::new(move |w| { let _ = tx.send(w); }), tones: Box::new(|| Tones::new(true, false, None, false)), track: false };
        let h = window(s).unwrap();
        // A program in front, which has the keys.
        let program = unsafe {
            let p = CreateWindowExW(Default::default(), w!("STATIC"), w!("A program"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 600, 400, None, None, None, None).unwrap();
            let _ = SetForegroundWindow(p);
            p
        };
        let front = || unsafe { (GetForegroundWindow(), windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow()) };
        turn(50);
        let had = front();
        assert_eq!(had.1, program);
        WINDOW.store(h.0 as isize, SeqCst);
        let (m, _) = vt_win::primary_monitor();
        let post = |msg, w: usize, x: i32, y: i32| unsafe { PostMessageW(Some(h), msg, WPARAM(w), LPARAM(((y << 16) | (x & 0xffff)) as isize)).unwrap() };
        let of = |class: &str| windows().into_iter().find(|w| w.0 == class).map(|w| w.1);

        change(|h| (h.wanted, h.bars) = (true, true));
        turn(50);
        assert_eq!(of("MacIntoPcCorner"), None, "nobody has said where");
        // The three places of the dock, each with its own height.
        for (what, work, high) in [("dock below", Rect { h: m.h - 120, ..m }, 120), ("dock hides itself", m, 72), ("dock at a side", Rect { x: 120, w: m.w - 120, ..m }, 72)] {
            place(m, work, m.y + m.h, K);
            turn(50);
            assert_eq!(of("MacIntoPcCorner"), Some(Rect { x: m.x + m.w - 18, y: m.y + m.h - high, w: 18, h: high }), "{what}");
        }
        note("three places, at a scale of 1.5: ok");
        place(m, Rect { h: m.h - 120, ..m }, m.y + m.h - 72, K);
        turn(50);
        assert_eq!(of("MacIntoPcCorner"), None, "a taskbar of Windows is there, with its own corner");
        place(m, Rect { h: m.h - 120, ..m }, m.y + m.h, K);
        turn(50);
        let ex = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32;
        assert_eq!(ex & (WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW).0, (WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW).0);
        assert_eq!((of("MacIntoPcCornerHint"), threads()), (None, 0), "at rest: nothing is drawn, and no thread is ours");

        // The mouse comes, rests, and goes.
        post(WM_MOUSEMOVE, 0, 9, 60);
        turn(250);
        let show = STRIP.with(|s| s.borrow().as_ref().unwrap().show.clone()).expect("the line");
        let r = of("MacIntoPcCornerHint").expect("the line shows");
        assert!(show.shown_once() && (r.x + r.w, r.y + r.h) == (m.x + m.w, m.y + m.h) && r.h > 120, "{r:?}");
        assert_eq!(threads(), 1);
        for _ in 0..5 { post(WM_MOUSEMOVE, 0, 9, 62); }
        turn(50);
        assert_eq!(windows().iter().filter(|w| w.0 == "MacIntoPcCornerHint").count(), 1, "one line, however it moves");
        // The dock slides away meanwhile: it shrinks only when the mouse has gone.
        let (strip, square) = (Rect { x: m.x + m.w - 18, y: m.y + m.h - 120, w: 18, h: 120 }, Rect { x: m.x + m.w - 12, y: m.y + m.h - 12, w: 12, h: 12 });
        change(|h| h.dock = false);
        turn(50);
        assert_eq!(of("MacIntoPcCorner"), Some(strip));
        post(WM_MOUSELEAVE, 0, 0, 0);
        turn(400);
        assert_eq!((of("MacIntoPcCorner"), of("MacIntoPcCornerHint")), (Some(square), None));
        change(|h| h.dock = true);
        for _ in 0..40 { if threads() == 0 { break; } turn(50); }
        assert_eq!((threads(), of("MacIntoPcCorner").is_some()), (0, true), "all is as before");
        note("line under the mouse only, and its thread went with it: ok");

        // One click, one order. A press that ends elsewhere is none, nor is a release that began elsewhere.
        assert!(orders.try_recv().is_err());
        for (msgs, want) in [(vec![WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP], 1), (vec![WM_LBUTTONDOWN, WM_MOUSELEAVE], 0), (vec![WM_MOUSEMOVE, WM_LBUTTONUP], 0), (vec![WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONDOWN, WM_LBUTTONUP], 2)] {
            for msg in &msgs { post(*msg, 0, 17, 119); }
            turn(60);
            assert_eq!(orders.try_iter().collect::<Vec<_>>(), vec![What::Desktop; want], "{msgs:?}");
        }
        assert_eq!(unsafe { SendMessageW(h, WM_MOUSEACTIVATE, None, None) }.0, MA_NOACTIVATE as isize);
        post(WM_RBUTTONUP, 0, 5, 60);
        turn(60);
        assert_eq!(orders.try_iter().collect::<Vec<_>>(), [What::Menu(m.x + m.w - 18 + 5, m.y + m.h - 120)]);
        assert_eq!(front(), had, "the program still has the keys");
        note("one order for one click, and nobody lost the keys: ok");

        // Another program fills the screen under it, and the dock goes and comes three times.
        post(WM_MOUSELEAVE, 0, 0, 0);
        turn(300);
        let other = Program::start();
        let (right, low) = (m.x + m.w, m.y + m.h);
        let under = |x: i32, y: i32| unsafe { WindowFromPoint(windows::Win32::Foundation::POINT { x, y }) };
        let over = |a: HWND, b: HWND| { let mut n = a; loop { match unsafe { GetWindow(n, GW_HWNDNEXT) } { Ok(x) if x == b => return true, Ok(x) => n = x, Err(_) => return false } } };
        // As Windows does it: to whatever lies there, in its own px.
        let click = |x: i32, y: i32| {
            let to = under(x, y);
            let mut p = windows::Win32::Foundation::POINT { x, y };
            unsafe { let _ = windows::Win32::Graphics::Gdi::ScreenToClient(to, &mut p); }
            for msg in [WM_LBUTTONDOWN, WM_LBUTTONUP] { unsafe { PostMessageW(Some(to), msg, WPARAM(0), LPARAM(((p.y << 16) | (p.x & 0xffff)) as isize)).unwrap() }; }
            turn(80);
            to
        };
        let had = front();
        for round in 1..=3 {
            for (dock, want) in [(false, square), (true, strip)] {
                change(|h| h.dock = dock);
                turn(60);
                let what = format!("round {round}, the dock shows: {dock}");
                assert_eq!(of("MacIntoPcCorner"), Some(want), "{what}");
                assert!(over(h, other.h) && unsafe { IsZoomed(other.h) }.as_bool(), "{what}: over the maximized window");
                let before = other.clicks();
                assert_eq!((click(right - 1, low - 1), orders.try_iter().collect::<Vec<_>>(), other.clicks()), (h, vec![What::Desktop], before), "{what}");
                // 9 css px further left.
                let beside = click(right - 1 - 14, low - 1);
                let hit = if dock { (h, 1, before) } else { (other.h, 0, before + 1) };
                assert_eq!((beside, orders.try_iter().count(), other.clicks()), hit, "{what}");
                assert_eq!([keeps(right - 1, low - 1), keeps(right - 12, low - 12), keeps(right - 13, low - 1), keeps(right - 1, low - 13)], [!dock, !dock, false, false], "{what}: whom the lower edge belongs to");
                assert_eq!(front(), had, "{what}");
            }
        }
        // On the square: the same line at the same place, and only the square takes the mouse.
        change(|h| h.dock = false);
        turn(60);
        post(WM_MOUSEMOVE, 0, 6, 6);
        turn(250);
        assert_eq!((of("MacIntoPcCorner"), of("MacIntoPcCornerHint")), (Some(square), Some(r)));
        assert_eq!((under(right - 9, low - 60), under(right - 1, low - 1)), (other.h, h), "the line is not hit");
        change(|h| h.dock = true);
        turn(60);
        assert_eq!(of("MacIntoPcCorner"), Some(strip), "the dock came for another reason, under the resting mouse");
        post(WM_MOUSELEAVE, 0, 0, 0);
        turn(300);
        drop(other);
        note("two forms, three times, over a maximized window: ok");

        // It goes under the mouse: a full-screen window, Mission Control, Launchpad, the switch.
        for hide in [&|h: &mut Here| h.bars = !h.bars, &|h: &mut Here| h.mission = !h.mission, &|h: &mut Here| h.wanted = !h.wanted] as [&dyn Fn(&mut Here); 3] {
            post(WM_MOUSEMOVE, 0, 9, 60);
            turn(80);
            change(hide);
            turn(400);
            assert_eq!((of("MacIntoPcCorner"), of("MacIntoPcCornerHint")), (None, None));
            change(hide);
            turn(60);
            assert!(of("MacIntoPcCorner").is_some() && of("MacIntoPcCornerHint").is_none());
        }
        change(|h| h.launchpad = program.0 as isize); // a window that shows stands in for it
        turn(60);
        assert_eq!(of("MacIntoPcCorner"), None);
        launchpad_gone();
        turn(60);
        assert!(of("MacIntoPcCorner").is_some());
        note("to the end");
    }
}
