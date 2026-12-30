//! Live pictures of other windows (DWM thumbnails) for Mission Control and the app switcher.
//!
//! `show` puts one picture into a window of ours. `Stage` is the ground of Mission Control: a plain window over the whole
//! primary monitor with the dimmed desktop and the pictures of all windows, which it moves on a thread of its own in step with
//! the screen. What is written and clicked lies in a see-through window above it. All coordinates are physical pixels.
//!
//! Every update of a picture costs time, so while things move there is one picture for each window, with square corners.
//! Once all is at rest a second window with the same pictures, their corners cut round, is made ready and laid over it. When
//! something moves again that one only has to be hidden.
use crate::{pump, sys, Rect};
use std::cell::{Cell, RefCell};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::{GetStockObject, BLACK_BRUSH, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::*;

// ---------------------------------------------------------------- one picture

/// One live picture. Dropping it takes it off.
pub struct Thumb {
    id: isize,
    /// What Windows was told last. Only what is new is told again.
    last: Cell<Option<Told>>,
}
/// Part of the picture, place, opacity.
type Told = (Option<Rect>, Rect, u8);
impl Drop for Thumb {
    fn drop(&mut self) {
        let _ = unsafe { DwmUnregisterThumbnail(self.id) };
    }
}

fn edges(r: Rect) -> RECT {
    RECT { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h }
}

fn from_edges(r: RECT) -> Rect {
    Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
}

/// Shows `source` inside our window `host`, at `to` in physical px of the client area.
pub fn show(host: i64, source: i64, to: Rect, opacity: u8) -> Option<Thumb> {
    let thumb = Thumb::new(sys::hwnd(host), sys::hwnd(source))?;
    thumb.place(to, opacity).then_some(thumb)
}

impl Thumb {
    /// Registered, but not to be seen yet.
    fn new(host: HWND, source: HWND) -> Option<Thumb> {
        unsafe { DwmRegisterThumbnail(host, source) }.ok().map(|id| Thumb { id, last: Cell::new(None) })
    }
    fn size(&self) -> Option<(i32, i32)> {
        let size = unsafe { DwmQueryThumbnailSourceSize(self.id) }.ok()?;
        (size.cx > 0 && size.cy > 0).then_some((size.cx, size.cy))
    }
    /// False: the window is gone.
    pub fn place(&self, to: Rect, opacity: u8) -> bool {
        self.draw(None, to, opacity)
    }
    /// `part`: what of the picture is shown, all of it when None. Without any size it is hidden.
    fn draw(&self, part: Option<Rect>, to: Rect, opacity: u8) -> bool {
        let now = (part, to, opacity);
        let last = self.last.get();
        if last == Some(now) {
            return true;
        }
        let done = unsafe { DwmUpdateThumbnailProperties(self.id, &news(last, now)) }.is_ok();
        self.last.set(done.then_some(now));
        done
    }
}

fn news(last: Option<Told>, now: Told) -> DWM_THUMBNAIL_PROPERTIES {
    let seen = |t: &Told| t.1.w > 0 && t.1.h > 0 && t.2 > 0;
    let mut p = DWM_THUMBNAIL_PROPERTIES::default();
    if !seen(&now) {
        p.dwFlags = DWM_TNP_VISIBLE; // and fVisible is false
        return p;
    }
    let last = last.filter(seen);
    let (part, to, opacity) = now;
    if last.is_none() {
        p.dwFlags |= DWM_TNP_VISIBLE;
        p.fVisible = true.into();
    }
    if last.is_none_or(|l| l.1 != to) {
        p.dwFlags |= DWM_TNP_RECTDESTINATION;
        p.rcDestination = edges(to);
    }
    if last.is_none_or(|l| l.2 != opacity) {
        p.dwFlags |= DWM_TNP_OPACITY;
        p.opacity = opacity;
    }
    if let Some(part) = part.filter(|&part| last.is_none_or(|l| l.0 != Some(part))) {
        p.dwFlags |= DWM_TNP_RECTSOURCE;
        p.rcSource = edges(part);
    }
    p
}

/// The visible frame of a window on the screen, without its invisible borders. None: minimised or gone.
pub fn frame(hwnd: i64) -> Option<Rect> {
    let _px = sys::PhysicalPixels::enter();
    let h = sys::hwnd(hwnd);
    if !sys::is_window(h) || unsafe { IsIconic(h) }.as_bool() {
        return None;
    }
    let mut r = RECT::default();
    unsafe { DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32) }.ok()?;
    Some(from_edges(r)).filter(|r| r.w > 0 && r.h > 0)
}

/// Most of the window is on the primary monitor.
pub fn on_primary(hwnd: i64) -> bool {
    sys::monitor_of(sys::hwnd(hwnd)) == sys::primary()
}

// ---------------------------------------------------------------- places and motion, without Windows

/// The way in and the way out, and the way from one place to another in between. MOVE and SHIFT in ui/mission.js are the same.
const LENGTH: Duration = Duration::from_millis(280);
const SHIFT: Duration = Duration::from_millis(230);
/// The strip with the desktops, css px, as in ui/mission.js: on the way out it goes up by its height, and the small desktop with it.
const STRIP: f64 = 170.0;
/// The desktop loses a fifth of its light: it stands over black.
const DIM: f64 = 0.2;
/// At rest: at most so many pictures for all windows together.
const BUDGET: usize = 480;
const MOST_ROWS: usize = 10;

/// A picture cannot be cut round, so its first and last lines are rows of their own that begin further in.
/// So many rows for each end.
fn corner_rows(windows: usize) -> usize {
    (BUDGET / windows.max(1)).saturating_sub(1).div_euclid(2).clamp(2, MOST_ROWS)
}

/// The corners of a small window, css px. The same rule as `corner` in ui/mission.js, which draws the edge over it.
fn corner(w: f64, h: f64) -> f64 {
    (w.min(h) * 0.05).min(10.0)
}
/// The same in px, for a piece of the stage. The small desktop is square, as on the Mac.
fn radius(hwnd: i64, to: Rect, scale: f64) -> f64 {
    if hwnd == DESKTOP { 0.0 } else { corner(to.w as f64 / scale, to.h as f64 / scale) * scale }
}

/// (top, bottom, inset) of every row, from the upper edge of a picture `h` high: `n` rows, the middle, `n` rows.
fn rows(h: i32, radius: f64, n: usize) -> Vec<(i32, i32, i32)> {
    let radius = radius.clamp(0.0, (h.max(0) / 2) as f64); // whole lines: the two ends never meet
    let edge = |i: usize| (radius * i as f64 / n.max(1) as f64).round() as i32;
    let mut out = Vec::with_capacity(2 * n + 1);
    for i in 0..n {
        let (top, bottom) = (edge(i), edge(i + 1));
        let up = radius - (top + bottom) as f64 / 2.0;
        let inset = radius - (radius * radius - up * up).max(0.0).sqrt();
        out.push((top, bottom, inset.round() as i32));
    }
    let end = edge(n);
    let below: Vec<_> = out.iter().rev().map(|&(top, bottom, inset)| (h - bottom, h - top, inset)).collect();
    out.push((end, h - end, 0));
    out.extend(below);
    out
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}
impl From<Rect> for Place {
    fn from(r: Rect) -> Place {
        Place { x: r.x as f64, y: r.y as f64, w: r.w as f64, h: r.h as f64 }
    }
}
impl Place {
    fn towards(self, to: Place, t: f64) -> Place {
        let mix = |a: f64, b: f64| a + (b - a) * t;
        Place { x: mix(self.x, to.x), y: mix(self.y, to.y), w: mix(self.w, to.w), h: mix(self.h, to.h) }
    }
    /// The edges are rounded, not the size, so neighbours never overlap by a pixel.
    fn px(self) -> Rect {
        let (x, y) = (self.x.round() as i32, self.y.round() as i32);
        Rect { x, y, w: (self.x + self.w).round() as i32 - x, h: (self.y + self.h).round() as i32 - y }
    }
}

/// Fast at first, then it settles.
fn ease(t: f64) -> f64 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

struct Piece {
    hwnd: i64,
    from: Place,
    to: Place,
}

/// Everything that moves. `lift`: 0 is the desktop as it is, 1 is Mission Control.
#[derive(Default)]
struct Scene {
    pieces: Vec<Piece>,
    from: f64,
    to: f64,
    t: f64,
    length: Duration,
}
impl Scene {
    /// The moment comes from the clock: after a slow frame the next one is further on, and the end stays where it is.
    /// False: this is the last frame.
    fn tick(&mut self, since: Duration, still: bool) -> bool {
        self.t = if still { 1.0 } else { (since.as_secs_f64() / self.length.as_secs_f64()).min(1.0) };
        self.t < 1.0
    }
    fn lift(&self) -> f64 {
        self.from + (self.to - self.from) * ease(self.t)
    }
    fn at(&self, p: &Piece) -> Place {
        p.from.towards(p.to, ease(self.t))
    }
    fn add(&mut self, hwnd: i64, at: Rect) {
        let at = Place::from(at);
        self.pieces.push(Piece { hwnd, from: at, to: at });
    }
    /// From wherever everything is now. `goal` None: it stays where it is. What had no size yet was not to be seen: it begins at its place.
    fn go(&mut self, lift: f64, goal: impl Fn(i64) -> Option<Rect>) {
        let now: Vec<Place> = self.pieces.iter().map(|p| self.at(p)).collect();
        self.from = self.lift();
        // Anything that moves while Mission Control is open stays in it.
        self.length = if self.to == 1.0 && lift == 1.0 { SHIFT } else { LENGTH };
        for (p, now) in self.pieces.iter_mut().zip(now) {
            p.to = goal(p.hwnd).map_or(now, Place::from);
            p.from = if now.w > 0.0 { now } else { p.to };
        }
        (self.to, self.t) = (lift, 0.0);
    }
    /// There at once, whatever the others do.
    fn put(&mut self, hwnd: i64, at: Rect) {
        for p in self.pieces.iter_mut().filter(|p| p.hwnd == hwnd) {
            (p.from, p.to) = (at.into(), at.into());
        }
    }
    /// Where the small desktop is once it has gone up with the strip. None: it has no place.
    fn above(&self, scale: f64) -> Option<Rect> {
        let r = self.at(self.pieces.iter().find(|p| p.hwnd == DESKTOP)?).px();
        (r.w > 0).then(|| Rect { y: r.y - (STRIP * scale).round() as i32, ..r })
    }
    /// The window comes before all others.
    fn raise(&mut self, hwnd: i64) {
        if let Some(i) = self.pieces.iter().position(|p| p.hwnd == hwnd) {
            let p = self.pieces.remove(i);
            self.pieces.push(p);
        }
    }
}

// ---------------------------------------------------------------- the stage

/// Stands for the desktop itself in `place`: a small live picture of it.
pub const DESKTOP: i64 = 0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Item {
    pub hwnd: i64,
    /// Its true frame on the screen.
    pub at: Rect,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    /// Everything is where it really is, and the stage is hidden.
    Back,
    /// Esc was pressed, or the ground itself was clicked: then nothing lies above it any more.
    Esc,
    /// Monitors changed, the PC was locked, Windows asks for permission: end at once.
    Broken,
    /// Another program came to the front.
    Front(i64),
    /// A window of the stage was closed, hidden or minimised.
    Gone(i64),
    /// Another program has the Esc key: only the page can hear it.
    NoEsc,
}

/// One frame of a motion.
#[derive(Debug, Clone, Copy)]
pub struct Beat {
    pub whole: Duration,
    /// Of that: telling Windows where the pictures are. Nearly all of the rest is waiting for the screen.
    pub updates: Duration,
}

enum Wish {
    /// Front to back.
    Show { items: Vec<Item>, monitor: Rect, scale: f64, below: i64 },
    Place(Vec<(i64, Rect)>),
    Carry(i64, Rect),
    Back(Option<i64>),
    Remove(i64),
    Hide,
}

#[derive(Default)]
struct Shared {
    wishes: Mutex<Vec<Wish>>,
    window: AtomicI64,
    /// The second window, for the round corners.
    rest: AtomicI64,
    beats: Mutex<Vec<Beat>>,
    /// Pictures while things move, and more of them at rest.
    moving: AtomicUsize,
    resting: AtomicUsize,
}
fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

const CLASS: PCWSTR = w!("MacIntoPcMission");
/// Tells the taskbar that a window over the whole monitor is not a full-screen program.
const NOT_FULLSCREEN: PCWSTR = w!("NonRudeHWND");
const WM_WISH: u32 = WM_APP + 1;
const ESC: i32 = 1;

fn flag(h: HWND, what: DWMWINDOWATTRIBUTE, on: bool) {
    let on = BOOL::from(on);
    let _ = unsafe { DwmSetWindowAttribute(h, what, (&raw const on).cast(), size_of::<BOOL>() as u32) };
}

fn still() -> bool {
    let mut on = BOOL(1);
    let r = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), Default::default()) };
    r.is_ok() && !on.as_bool()
}

struct Host(HWND);
impl Host {
    fn new() -> Result<Host, String> {
        let failed = |e: windows::core::Error| format!("no window for Mission Control: {e}");
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None).map_err(failed)?.into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(on_message),
                hInstance: instance,
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassW(&class); // fails when an earlier start did it already; if it matters the next call tells
            let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let h = CreateWindowExW(ex, CLASS, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(instance), None).map_err(failed)?;
            flag(h, DWMWA_TRANSITIONS_FORCEDISABLED, true); // it must be there at once, not grow
            let _ = SetPropW(h, NOT_FULLSCREEN, Some(HANDLE(1 as _)));
            Ok(Host(h))
        }
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        unsafe {
            let _ = RemovePropW(self.0, NOT_FULLSCREEN);
            let _ = DestroyWindow(self.0);
        }
    }
}

/// The picture of one piece while it moves.
struct Film {
    hwnd: i64,
    thumb: Thumb,
    size: (i32, i32),
    /// What of the picture is shown.
    part: Rect,
}
impl Film {
    fn new(host: HWND, hwnd: i64, monitor: Rect) -> Option<Film> {
        let source = source(hwnd)?;
        let thumb = Thumb::new(host, source)?;
        let size = thumb.size()?;
        let part = if hwnd == DESKTOP { desktop_part(source, monitor)? } else { Rect { x: 0, y: 0, w: size.0, h: size.1 } };
        Some(Film { hwnd, thumb, size, part })
    }
}

fn source(hwnd: i64) -> Option<HWND> {
    if hwnd == DESKTOP { desktop_window() } else { Some(sys::hwnd(hwnd)) }
}

/// The same picture at rest, in rows, so that its corners are round. None: the window is gone.
fn round(host: HWND, hwnd: i64, slices: &[(Rect, Rect)]) -> Option<Vec<Thumb>> {
    let source = source(hwnd)?;
    let mut out = Vec::with_capacity(slices.len());
    for &(dest, part) in slices {
        let thumb = Thumb::new(host, source)?;
        if !thumb.draw(Some(part), dest, 255) {
            return None;
        }
        out.push(thumb);
    }
    Some(out)
}

/// (where in our window, what of the picture) for every row that is not empty.
fn slices(part: Rect, to: Rect, radius: f64, n: usize) -> Vec<(Rect, Rect)> {
    let (w, h) = (to.w.max(1) as f64, to.h.max(1) as f64);
    let x = |v: i32| part.x + (v as f64 * part.w as f64 / w).round() as i32;
    let y = |v: i32| part.y + (v as f64 * part.h as f64 / h).round() as i32;
    let slice = |(top, bottom, inset): (i32, i32, i32)| {
        let dest = Rect { x: to.x + inset, y: to.y + top, w: to.w - 2 * inset, h: bottom - top };
        let (left, up) = (x(inset), y(top));
        (dest, Rect { x: left, y: up, w: (x(to.w - inset) - left).max(1), h: (y(bottom) - up).max(1) })
    };
    rows(to.h, radius, n).into_iter().map(slice).filter(|(d, _)| d.w > 0 && d.h > 0).collect()
}

/// The window that carries the wallpaper and the icons of the desktop.
fn desktop_window() -> Option<HWND> {
    unsafe { FindWindowW(w!("Progman"), None) }.ok().filter(|h| !h.is_invalid())
}

/// The desktop lies over all monitors; this is the part on ours.
fn desktop_part(desktop: HWND, monitor: Rect) -> Option<Rect> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(desktop, &mut r) }.ok()?;
    Some(Rect { x: monitor.x - r.left, y: monitor.y - r.top, ..monitor })
}

struct Ground {
    thumb: Thumb,
    part: Rect,
}
impl Ground {
    fn new(host: HWND, monitor: Rect) -> Option<Ground> {
        let desktop = desktop_window()?;
        Some(Ground { thumb: Thumb::new(host, desktop)?, part: desktop_part(desktop, monitor)? })
    }
    fn draw(&self, monitor: Rect, lift: f64) {
        self.thumb.draw(Some(self.part), Rect { x: 0, y: 0, ..monitor }, (255.0 * (1.0 - DIM * lift)).round() as u8);
    }
}

/// The second window while it is made ready and shown.
struct Rest {
    _ground: Option<Ground>,
    thumbs: Vec<Thumb>,
    /// Pieces that are still to be done, one at a time: a wish never waits for all of them.
    todo: Vec<i64>,
    /// For each end of a picture.
    rows: usize,
    shown: bool,
}

struct Hooks(Vec<HWINEVENTHOOK>);
impl Drop for Hooks {
    fn drop(&mut self) {
        for &hook in &self.0 {
            let _ = unsafe { UnhookWinEvent(hook) };
        }
    }
}

/// What there is only while the stage is on the screen.
struct Show {
    ground: Option<Ground>,
    films: Vec<Film>,
    scene: Scene,
    monitor: Rect,
    scale: f64,
    leaving: bool,
    moving: Option<Instant>,
    /// This one follows the pointer.
    carried: Option<i64>,
    /// The user wants no animations.
    still: bool,
    rest: Option<Rest>,
    /// Hidden, but not taken down yet: that takes time, and a motion must not wait for it.
    old: Vec<Rest>,
    /// The window of the page.
    below: i64,
    _hooks: Hooks,
}

impl Show {
    /// Draws everything as it is now. Pictures of windows that are gone are taken out.
    fn draw(&mut self) {
        let lift = self.scene.lift();
        if let Some(g) = &self.ground {
            g.draw(self.monitor, lift);
        }
        let mut dead = Vec::new();
        for p in &self.scene.pieces {
            let Some(film) = self.films.iter().find(|f| f.hwnd == p.hwnd) else { continue };
            if !film.thumb.draw(Some(film.part), self.on_stage(p), 255) {
                dead.push(p.hwnd);
            }
        }
        for hwnd in dead {
            self.remove(hwnd);
        }
    }
    /// Where the piece is now, px of our window.
    fn on_stage(&self, p: &Piece) -> Rect {
        let at = self.scene.at(p);
        Place { x: at.x - self.monitor.x as f64, y: at.y - self.monitor.y as f64, ..at }.px()
    }
    /// The rows of a piece at rest. None: it is gone.
    fn cut(&self, hwnd: i64, n: usize) -> Option<Vec<(Rect, Rect)>> {
        let piece = self.scene.pieces.iter().find(|p| p.hwnd == hwnd)?;
        let film = self.films.iter().find(|f| f.hwnd == hwnd)?;
        let to = self.on_stage(piece);
        Some(slices(film.part, to, radius(hwnd, to, self.scale), n))
    }
    fn remove(&mut self, hwnd: i64) {
        self.scene.pieces.retain(|p| p.hwnd != hwnd);
        self.films.retain(|f| f.hwnd != hwnd);
    }
}

struct Actor {
    host: Host,
    rest: Host,
    shared: Arc<Shared>,
    tell: Box<dyn Fn(Event) + Send>,
    busy: Cell<bool>,
    show: RefCell<Option<Show>>,
}

thread_local! {
    static ACTOR: RefCell<Option<Rc<Actor>>> = const { RefCell::new(None) };
}
fn actor() -> Option<Rc<Actor>> {
    ACTOR.try_with(|a| a.try_borrow().ok().and_then(|a| a.clone())).ok().flatten()
}

impl Actor {
    /// Wishes first, then the next frame, until nothing moves. Messages are taken in between, and may bring new wishes.
    fn work(&self) {
        if self.busy.replace(true) {
            return;
        }
        let mut last: Option<Instant> = None;
        loop {
            let begin = Instant::now();
            let wishes = std::mem::take(&mut *hold(&self.shared.wishes));
            for wish in wishes {
                if catch_unwind(AssertUnwindSafe(|| self.fulfil(wish))).is_err() {
                    self.hide();
                    (self.tell)(Event::Broken);
                }
            }
            let Some(updates) = self.frame() else {
                last = None;
                // Nothing moves: time for the corners.
                if (self.round_off() || !hold(&self.shared.wishes).is_empty()) && self.mail().is_some() {
                    continue;
                }
                break;
            };
            if self.beat().is_none() {
                break;
            }
            let now = Instant::now();
            hold(&self.shared.beats).push(Beat { whole: now - last.unwrap_or(begin), updates });
            last = Some(now);
        }
        self.busy.set(false);
    }

    /// Draws one frame and tells how long that took. None: nothing moves.
    fn frame(&self) -> Option<Duration> {
        let (took, arrived) = {
            let mut show = self.show.borrow_mut();
            let show = show.as_mut()?;
            let since = show.moving?.elapsed();
            if !show.scene.tick(since, show.still) {
                show.moving = None;
            }
            let begin = Instant::now();
            show.draw();
            (begin.elapsed(), show.moving.is_none() && show.leaving)
        };
        if arrived {
            // The real windows get two more frames to come up behind their pictures.
            let _ = self.beat().and_then(|_| self.beat());
            let old = self.leave();
            (self.tell)(Event::Back);
            drop(old); // takes a while, and nobody has to wait for it
            return None;
        }
        Some(took)
    }

    /// At rest: makes the round corners of one more window. When all are done they are laid over the square ones.
    /// False: nothing is left to do.
    fn round_off(&self) -> bool {
        let mut show = self.show.borrow_mut();
        let Some(show) = show.as_mut() else { return false };
        if show.moving.is_some() || show.leaving || show.carried.is_some() || show.scene.to < 1.0 {
            return false;
        }
        if show.old.pop().is_some() {
            return true;
        }
        let (host, monitor) = (self.rest.0, show.monitor);
        let Some(mut rest) = show.rest.take() else {
            let ground = Ground::new(host, monitor);
            if let Some(g) = &ground {
                g.draw(monitor, 1.0);
            }
            let todo: Vec<i64> = show.scene.pieces.iter().map(|p| p.hwnd).collect();
            let rows = corner_rows(todo.len());
            show.rest = Some(Rest { _ground: ground, thumbs: Vec::new(), todo, rows, shown: false });
            return true;
        };
        let mut more = false;
        if let Some(hwnd) = rest.todo.pop() {
            let made = show.cut(hwnd, rest.rows).and_then(|slices| round(host, hwnd, &slices));
            rest.thumbs.extend(made.into_iter().flatten());
            more = true;
        } else if !rest.shown {
            rest.shown = true;
            self.shared.resting.store(rest.thumbs.len() + 1, SeqCst);
            // It comes right above the first one. Should that fail, the corners stay square.
            raise(host, show.below, monitor);
        }
        show.rest = Some(rest);
        more
    }

    /// The square pictures are the ones that count again.
    fn unround(&self, show: &mut Show) {
        if let Some(rest) = show.rest.take() {
            let _ = unsafe { ShowWindow(self.rest.0, SW_HIDE) };
            show.old.push(rest);
        }
    }

    /// Wait for the next picture of the screen and take the mail. None: the thread ends.
    fn beat(&self) -> Option<()> {
        if unsafe { DwmFlush() }.is_err() {
            std::thread::sleep(Duration::from_millis(8));
        }
        self.mail()
    }

    fn mail(&self) -> Option<()> {
        let mut msg = MSG::default();
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            if msg.message == WM_QUIT {
                unsafe { PostQuitMessage(0) }; // the loop outside must see it too
                return None;
            }
            unsafe { DispatchMessageW(&msg) };
        }
        Some(())
    }

    fn fulfil(&self, wish: Wish) {
        match wish {
            Wish::Show { items, monitor, scale, below } => {
                self.hide();
                let show = self.prepare(items, monitor, scale, below);
                *self.show.borrow_mut() = Some(show);
                if !raise(self.host.0, below, monitor) {
                    self.hide();
                    return (self.tell)(Event::Broken);
                }
                // Whatever becomes of the page above, Esc ends it. When another program has the key, the page hears it instead.
                if unsafe { RegisterHotKey(Some(self.host.0), ESC, MOD_NOREPEAT, VK_ESCAPE.0 as u32) }.is_err() {
                    (self.tell)(Event::NoEsc);
                }
            }
            Wish::Place(slots) => self.go(false, |hwnd| slots.iter().find(|s| s.0 == hwnd).map(|s| s.1), None),
            Wish::Carry(hwnd, to) => {
                let mut show = self.show.borrow_mut();
                let Some(show) = show.as_mut().filter(|s| !s.leaving) else { return };
                if show.carried != Some(hwnd) {
                    self.on_top(show, hwnd);
                    show.carried = Some(hwnd);
                }
                show.scene.put(hwnd, to);
                show.draw();
                self.unround(show);
            }
            Wish::Back(top) => {
                self.free_esc();
                let desktop = self.show.borrow().as_ref().and_then(|s| s.scene.above(s.scale));
                // Asked anew: a window may have moved meanwhile.
                self.go(true, |hwnd| if hwnd == DESKTOP { desktop } else { frame(hwnd) }, top);
            }
            Wish::Remove(hwnd) => {
                if let Some(show) = self.show.borrow_mut().as_mut() {
                    self.unround(show);
                    show.remove(hwnd);
                }
            }
            Wish::Hide => self.hide(),
        }
    }

    fn prepare(&self, items: Vec<Item>, monitor: Rect, scale: f64, below: i64) -> Show {
        let host = self.host.0;
        // First the ground, then the windows from the last to the first: what is registered later lies above.
        let mut show = Show {
            ground: Ground::new(host, monitor),
            films: Vec::new(),
            scene: Scene::default(),
            monitor,
            scale: scale.max(0.5),
            leaving: false,
            moving: None,
            carried: None,
            still: still(),
            rest: None,
            old: Vec::new(),
            below,
            _hooks: watch(),
        };
        for item in items.iter().rev() {
            if let Some(film) = Film::new(host, item.hwnd, monitor) {
                show.films.push(film);
                show.scene.add(item.hwnd, item.at);
            }
        }
        if let Some(film) = Film::new(host, DESKTOP, monitor) {
            show.films.push(film);
            show.scene.add(DESKTOP, Rect { x: 0, y: 0, w: 0, h: 0 });
        }
        show.draw();
        self.shared.moving.store(show.films.len() + show.ground.is_some() as usize, SeqCst);
        self.shared.resting.store(0, SeqCst);
        show
    }

    /// Its picture is registered anew, so that it lies above the others.
    fn on_top(&self, show: &mut Show, hwnd: i64) {
        if let Some(film) = Film::new(self.host.0, hwnd, show.monitor) {
            show.films.retain(|f| f.hwnd != hwnd);
            show.films.push(film);
            show.scene.raise(hwnd);
        }
    }

    fn go(&self, leaving: bool, goal: impl Fn(i64) -> Option<Rect>, top: Option<i64>) {
        let mut show = self.show.borrow_mut();
        let Some(show) = show.as_mut() else { return };
        if show.leaving {
            return; // there is no way back from the way back
        }
        if let Some(top) = top.filter(|&t| t != DESKTOP) {
            self.on_top(show, top);
        }
        for film in show.films.iter_mut().filter(|f| f.hwnd != DESKTOP) {
            if let Some(size) = film.thumb.size().filter(|&s| s != film.size) {
                (film.size, film.part) = (size, Rect { x: 0, y: 0, w: size.0, h: size.1 });
            }
        }
        if show.rest.is_some() {
            show.draw(); // the new picture on top has no place yet
            self.unround(show);
        }
        show.leaving = leaving;
        show.carried = show.carried.filter(|&h| goal(h).is_none()); // with a place it is let go
        show.scene.go(if leaving { 0.0 } else { 1.0 }, goal);
        show.moving = Some(Instant::now());
        hold(&self.shared.beats).clear();
    }

    fn free_esc(&self) {
        let _ = unsafe { UnregisterHotKey(Some(self.host.0), ESC) };
    }

    fn hide(&self) {
        drop(self.leave());
    }
    /// Off the screen. The pictures are only taken down when what this gives back is dropped.
    fn leave(&self) -> Option<Show> {
        for h in [self.rest.0, self.host.0] {
            let _ = unsafe { ShowWindow(h, SW_HIDE) };
        }
        self.free_esc();
        self.show.borrow_mut().take()
    }

    fn has(&self, hwnd: i64) -> bool {
        self.show.try_borrow().is_ok_and(|s| s.as_ref().is_some_and(|s| s.films.iter().any(|f| f.hwnd == hwnd)))
    }
}

/// Shows a window of the stage over the monitor, right under `below`.
fn raise(h: HWND, below: i64, monitor: Rect) -> bool {
    let after = if sys::is_window(sys::hwnd(below)) { sys::hwnd(below) } else { HWND_TOPMOST };
    flag(h, DWMWA_CLOAK, false);
    let flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW;
    unsafe { SetWindowPos(h, Some(after), monitor.x, monitor.y, monitor.w, monitor.h, flags) }.is_ok()
}

unsafe extern "system" fn on_message(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let tell = |event| {
        if let Some(actor) = actor() {
            (actor.tell)(event);
        }
        LRESULT(0)
    };
    match msg {
        WM_WISH => {
            if let Some(actor) = actor() {
                actor.work();
            }
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONUP | WM_HOTKEY => tell(Event::Esc),
        WM_DISPLAYCHANGE => tell(Event::Broken),
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

fn watch() -> Hooks {
    let mut hooks = Hooks(Vec::new());
    for (first, last) in [
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZESTART),
        (EVENT_SYSTEM_DESKTOPSWITCH, EVENT_SYSTEM_DESKTOPSWITCH),
        (EVENT_OBJECT_DESTROY, EVENT_OBJECT_DESTROY),
        (EVENT_OBJECT_HIDE, EVENT_OBJECT_HIDE),
        (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_CLOAKED),
    ] {
        // Our own windows too: the Finder is one of them.
        let hook = unsafe { SetWinEventHook(first, last, None, Some(on_event), 0, 0, WINEVENT_OUTOFCONTEXT) };
        if !hook.is_invalid() {
            hooks.0.push(hook);
        }
    }
    hooks
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, event: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    let locked = event == EVENT_SYSTEM_DESKTOPSWITCH;
    if !locked && (object != OBJID_WINDOW.0 || child != CHILDID_SELF as i32 || h.is_invalid()) {
        return;
    }
    let _ = catch_unwind(|| {
        let Some(actor) = actor() else { return };
        if locked {
            return (actor.tell)(Event::Broken);
        }
        let raw = sys::raw(h);
        if event == EVENT_SYSTEM_FOREGROUND {
            if !sys::is_ours(sys::window_ids(h).0) {
                (actor.tell)(Event::Front(raw));
            }
        } else if actor.has(raw) {
            (actor.tell)(Event::Gone(raw));
        }
    });
}

/// Everything the thread owns.
struct Setup {
    shared: Arc<Shared>,
    _pixels: sys::PhysicalPixels,
}
impl Drop for Setup {
    fn drop(&mut self) {
        self.shared.window.store(0, SeqCst);
        self.shared.rest.store(0, SeqCst);
        let actor = ACTOR.try_with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.take())).ok().flatten();
        if let Some(actor) = &actor {
            actor.hide();
        }
        drop(actor); // and with it the window
    }
}

/// The ground of Mission Control. Hidden until `show`. Dropping it removes it.
pub struct Stage {
    stop: Mutex<Option<pump::Stop>>,
    shared: Arc<Shared>,
}

/// `tell` is called on the thread of the stage and must not wait.
pub fn stage(tell: impl Fn(Event) + Send + 'static) -> Result<Stage, String> {
    let shared = Arc::new(Shared::default());
    let theirs = shared.clone();
    let stop = pump::spawn("mission", move || {
        let setup = Setup { shared: theirs.clone(), _pixels: sys::PhysicalPixels::enter() };
        let host = Host::new()?;
        let rest = Host::new()?;
        theirs.window.store(sys::raw(host.0), SeqCst);
        theirs.rest.store(sys::raw(rest.0), SeqCst);
        let actor = Actor { host, rest, shared: theirs, tell: Box::new(tell), busy: Cell::new(false), show: RefCell::new(None) };
        ACTOR.with(|a| *a.borrow_mut() = Some(Rc::new(actor)));
        Ok(setup)
    })?;
    Ok(Stage { stop: Mutex::new(Some(stop)), shared })
}

impl Stage {
    fn wish(&self, wish: Wish) -> bool {
        hold(&self.shared.wishes).push(wish);
        let h = sys::hwnd(self.shared.window.load(SeqCst));
        !h.is_invalid() && unsafe { PostMessageW(Some(h), WM_WISH, WPARAM(0), LPARAM(0)) }.is_ok()
    }
    /// Covers `monitor` with a picture of itself: the desktop, and `items` (front to back) at their true places.
    /// `below`: our window it stays under.
    pub fn show(&self, items: Vec<Item>, monitor: Rect, scale: f64, below: i64) -> bool {
        self.wish(Wish::Show { items, monitor, scale, below })
    }
    /// Where the pictures go, px of the screen, all in one motion. `DESKTOP` is the small desktop. A window without a place stays.
    pub fn place(&self, slots: Vec<(i64, Rect)>) -> bool {
        self.wish(Wish::Place(slots))
    }
    /// This window follows the pointer: there at once, above the others, until `place` names it again.
    pub fn carry(&self, hwnd: i64, to: Rect) -> bool {
        self.wish(Wish::Carry(hwnd, to))
    }
    /// All to their true places, `top` above the others. Then the stage hides and tells `Event::Back`.
    pub fn back(&self, top: Option<i64>) -> bool {
        self.wish(Wish::Back(top))
    }
    pub fn remove(&self, hwnd: i64) -> bool {
        self.wish(Wish::Remove(hwnd))
    }
    /// Off the screen at once, even when the thread of the stage hangs.
    pub fn hide(&self) {
        for window in [&self.shared.rest, &self.shared.window] {
            let h = sys::hwnd(window.load(SeqCst));
            if !h.is_invalid() {
                flag(h, DWMWA_CLOAK, true);
            }
        }
        self.wish(Wish::Hide);
    }
    /// The frames of the last motion.
    pub fn beats(&self) -> Vec<Beat> {
        hold(&self.shared.beats).clone()
    }
    /// Pictures that get a new place in every frame, and those for the round corners at rest (0: not there yet).
    pub fn pictures(&self) -> (usize, usize) {
        (self.shared.moving.load(SeqCst), self.shared.resting.load(SeqCst))
    }
    /// Waits for the thread, but at most half a second: it may hang inside Windows.
    pub fn stop(&self) {
        self.hide();
        let Some(stop) = hold(&self.stop).take() else { return };
        let (done, end) = channel();
        let helper = std::thread::Builder::new().name("mission end".into()).spawn(move || {
            stop();
            let _ = done.send(());
        });
        if helper.is_ok() {
            let _ = end.recv_timeout(Duration::from_millis(500));
        }
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn the_rows_fill_the_height_and_make_a_round_corner() {
        for (h, radius) in [(400, 15.0), (90, 6.8), (31, 40.0), (3, 0.0), (200, 0.4)] {
            for n in [2, 5, 10] {
                let rows = rows(h, radius, n);
                assert_eq!(rows.len(), 2 * n + 1);
                assert_eq!((rows[0].0, rows[2 * n].1), (0, h));
                assert!(rows.windows(2).all(|p| p[0].1 == p[1].0), "no gap and no overlap: {rows:?}");
                assert!(rows.iter().all(|r| r.1 >= r.0 && r.2 >= 0 && r.2 as f64 <= radius + 1.0));
                assert!(rows[..=n].windows(2).all(|p| p[0].2 >= p[1].2), "narrower towards the edge");
                assert_eq!(rows[n].2, 0);
                for i in 0..n {
                    assert_eq!(rows[i].2, rows[2 * n - i].2, "both ends alike");
                }
            }
        }
    }

    #[test]
    fn the_small_desktop_is_square_and_windows_are_round() {
        let to = r(900, 50, 216, 135);
        assert_eq!((radius(DESKTOP, to, 1.5), radius(7, to, 1.5)), (0.0, 6.75));
        assert_eq!(slices(r(0, 0, 1920, 1200), to, radius(DESKTOP, to, 1.5), 10), [(to, r(0, 0, 1920, 1200))], "one piece, nothing cut off");
    }

    #[test]
    fn many_windows_get_fewer_rows() {
        assert_eq!((corner_rows(1), corner_rows(14), corner_rows(40)), (10, 10, 5));
        assert_eq!((corner_rows(0), corner_rows(5000)), (10, 2));
        assert!((1..=90).all(|n| n * (2 * corner_rows(n) + 1) <= BUDGET), "never more than the budget");
    }

    fn scene() -> Scene {
        let mut s = Scene::default();
        s.add(1, r(100, 100, 800, 600));
        s.add(2, r(0, 0, 1920, 1080));
        s.add(DESKTOP, r(0, 0, 0, 0));
        s
    }
    fn at(s: &Scene, hwnd: i64) -> Rect {
        s.pieces.iter().find(|p| p.hwnd == hwnd).map(|p| s.at(p).px()).expect("the piece is there")
    }

    #[test]
    fn everything_goes_to_its_slot_and_back() {
        let mut s = scene();
        assert_eq!((s.lift(), at(&s, 1)), (0.0, r(100, 100, 800, 600)));
        s.go(1.0, |h| match h { 1 => Some(r(50, 200, 400, 300)), DESKTOP => Some(r(900, 50, 120, 68)), _ => None });
        assert_eq!(at(&s, 1), r(100, 100, 800, 600), "it begins where it is");
        assert_eq!(at(&s, DESKTOP), r(900, 50, 120, 68), "the small desktop does not travel");
        s.t = 1.0;
        assert_eq!((s.lift(), at(&s, 1)), (1.0, r(50, 200, 400, 300)));
        assert_eq!(at(&s, 2), r(0, 0, 1920, 1080), "no slot: it stays");
        s.go(0.0, |h| (h == 1).then_some(r(100, 100, 800, 600)));
        s.t = 1.0;
        assert_eq!((s.lift(), at(&s, 1)), (0.0, r(100, 100, 800, 600)));
        assert_eq!(at(&s, DESKTOP), r(900, 50, 120, 68), "no goal: it stays");
    }

    #[test]
    fn the_strip_grows_and_the_small_desktop_comes_down_with_it() {
        let mut s = scene();
        assert_eq!(s.above(1.5), None, "it has no place yet");
        s.go(1.0, |h| match h { 1 => Some(r(50, 90, 400, 300)), DESKTOP => Some(r(900, -146, 216, 135)), _ => None });
        assert_eq!((at(&s, DESKTOP), s.length), (r(900, -146, 216, 135), LENGTH), "above the screen, without a way");
        s.t = 1.0;
        s.go(1.0, |h| match h { 1 => Some(r(50, 290, 400, 300)), DESKTOP => Some(r(900, 79, 216, 135)), _ => None });
        assert_eq!(s.length, SHIFT);
        assert!(s.tick(Duration::from_millis(115), false));
        // Half of the time is seven eighths of the way, for all of them. The page counts the same.
        assert_eq!((s.lift(), at(&s, 1).y, at(&s, DESKTOP).y), (1.0, 90 + 175, 51));
        assert!(!s.tick(Duration::from_millis(230), false));
        assert_eq!(s.above(1.5), Some(r(900, 79 - 255, 216, 135)), "on the way out it goes up by the height of the strip");
        s.go(0.0, |_| None);
        assert_eq!(s.length, LENGTH);
    }

    #[test]
    fn a_carried_window_follows_the_pointer_while_the_others_move() {
        let mut s = scene();
        s.go(1.0, |_| Some(r(50, 90, 400, 300)));
        s.t = 1.0;
        s.put(1, r(300, 200, 400, 300));
        s.go(1.0, |h| (h != 1).then_some(r(50, 290, 400, 300)));
        s.t = 0.5;
        s.put(1, r(310, 150, 380, 280));
        s.t = 0.6;
        assert_eq!(at(&s, 1), r(310, 150, 380, 280));
        assert!(at(&s, 2).y > 90 && at(&s, 2).y < 290);
        s.go(1.0, |_| Some(r(50, 290, 400, 300)));
        assert_eq!(at(&s, 1), r(310, 150, 380, 280), "let go it flies from where it is");
    }

    #[test]
    fn turning_round_in_the_middle_never_jumps() {
        let mut s = scene();
        s.go(1.0, |_| Some(r(50, 200, 400, 300)));
        s.t = 0.4;
        let (lift, place) = (s.lift(), at(&s, 1));
        assert!(lift > 0.0 && lift < 1.0);
        s.go(0.0, |_| Some(r(100, 100, 800, 600)));
        assert_eq!((s.lift(), at(&s, 1)), (lift, place));
    }

    #[test]
    fn the_chosen_window_comes_to_the_top() {
        let mut s = scene();
        s.raise(1);
        assert_eq!(s.pieces.iter().map(|p| p.hwnd).collect::<Vec<_>>(), [2, DESKTOP, 1]);
        s.raise(99);
        assert_eq!(s.pieces.len(), 3);
    }

    #[test]
    fn a_slow_frame_skips_and_the_end_stays_where_it_is() {
        let mut s = scene();
        s.go(1.0, |_| Some(r(50, 200, 400, 300)));
        assert!(s.tick(Duration::from_millis(140), false));
        assert_eq!(s.t, 0.5);
        assert!(!s.tick(Duration::from_millis(281), false), "one frame of 141 ms: it is over all the same");
        assert_eq!((s.t, at(&s, 1)), (1.0, r(50, 200, 400, 300)));
        s.go(0.0, |_| None);
        assert!(!s.tick(Duration::ZERO, true), "no animations wanted: at once");
    }

    #[test]
    fn only_what_is_new_is_told_again() {
        let (part, a, b) = (Some(r(0, 0, 800, 600)), r(0, 0, 80, 60), r(5, 5, 80, 60));
        let all = DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY | DWM_TNP_RECTSOURCE;
        assert_eq!({ news(None, (part, a, 255)).dwFlags }, all);
        assert_eq!({ news(Some((part, a, 255)), (part, b, 255)).dwFlags }, DWM_TNP_RECTDESTINATION);
        assert_eq!({ news(Some((part, a, 255)), (part, a, 200)).dwFlags }, DWM_TNP_OPACITY);
        assert_eq!({ news(Some((part, a, 0)), (part, a, 9)).dwFlags }, all, "it was hidden");
        let gone = news(Some((part, a, 255)), (part, a, 0));
        assert!(gone.dwFlags == DWM_TNP_VISIBLE && !gone.fVisible.as_bool());
    }

    #[test]
    fn the_slices_show_the_whole_picture_but_the_corners() {
        let (part, to) = (r(100, 0, 1600, 1200), r(40, 50, 400, 300));
        let all = slices(part, to, 15.0, 10);
        assert!(all.len() <= 21 && all.iter().all(|(d, _)| d.w > 0 && d.h > 0));
        assert_eq!(all.iter().map(|(d, _)| d.h).sum::<i32>(), 300);
        for (dest, source) in all {
            assert!((source.x - 100 - (dest.x - 40) * 4).abs() <= 1 && (source.y - (dest.y - 50) * 4).abs() <= 1);
            assert!((source.w - dest.w * 4).abs() <= 1 && (source.h - dest.h * 4).abs() <= 1, "the same scale everywhere");
        }
    }

    /// The window of this test is never shown.
    #[test]
    fn a_minimised_window_has_no_frame() {
        let make = |style| unsafe { CreateWindowExW(WS_EX_NOACTIVATE, w!("STATIC"), w!(""), WS_POPUP | style, 10, 10, 200, 100, None, None, None, None) }.expect("a window");
        let (small, normal) = (make(WS_MINIMIZE), make(WINDOW_STYLE(0)));
        assert_eq!((frame(sys::raw(small)), frame(sys::raw(normal)).is_some()), (None, true));
        for h in [small, normal] {
            let _ = unsafe { DestroyWindow(h) };
        }
    }

    #[test]
    fn dead_windows_have_no_picture() {
        assert!(show(0, 0, r(0, 0, 10, 10), 255).is_none());
        assert_eq!(frame(0), None);
    }
}
