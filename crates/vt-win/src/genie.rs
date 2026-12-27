//! A minimised window pours into its icon on the dock.
//!
//! The picture is Windows' own live thumbnail of the window, registered once per horizontal strip: every strip shows its
//! slice of the window somewhere else. They are drawn into one click-through window of ours that covers the monitor and is
//! hidden between uses. All coordinates are physical pixels.
use crate::{pump, sys, windows_list, Rect};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicI64, Ordering::SeqCst};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::{
    CreateRectRgn, DeleteObject, GetStockObject, MonitorFromRect, BLACK_BRUSH, HBRUSH, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::*;

// ---------------------------------------------------------------- the shape, without Windows

const STRIPS: i32 = 90;
const POUR_IN: Duration = Duration::from_millis(420);
const POUR_OUT: Duration = Duration::from_millis(380);
/// Whatever happens, the overlay is gone after this.
const LIMIT: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strip {
    /// The slice of the window, from its top left corner.
    pub source: Rect,
    /// Where it is now, on the screen. Its height is 0 when it is squeezed to nothing.
    pub dest: Rect,
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The window `from` on its way into the icon `to`; t = 0: untouched, t = 1: inside the icon.
/// First the lower edge narrows and reaches the icon, then everything runs down between the two curved sides.
pub fn strips(from: Rect, to: Rect, t: f64) -> Vec<Strip> {
    let t = t.clamp(0.0, 1.0);
    let bend = smooth(t / 0.45);
    let late = ((t - 0.25) / 0.75).max(0.0);
    let fall = late * late * (1.6 - 0.6 * late); // slow at first, then faster and faster
    let (left, right) = (from.x as f64, (from.x + from.w) as f64);
    let (to_left, to_right) = (to.x as f64, (to.x + to.w) as f64);
    let top = lerp(from.y as f64, to.y as f64, fall);
    let bottom = lerp((from.y + from.h) as f64, (to.y + to.h) as f64, bend);
    let depth = ((to.y - from.y) as f64).max(1.0);

    let n = STRIPS.min(from.h).max(1);
    let cut = |i: i32| (from.h as i64 * i as i64 / n as i64) as i32;
    let y_at = |i: i32| lerp(top, bottom, cut(i) as f64 / from.h.max(1) as f64);
    (0..n)
        .map(|i| {
            let (y0, y1) = (y_at(i), y_at(i + 1));
            let side = bend * smooth(((y0 + y1) / 2.0 - from.y as f64) / depth);
            let (x0, x1) = (lerp(left, to_left, side).round() as i32, lerp(right, to_right, side).round() as i32);
            let (y0, y1) = (y0.round() as i32, y1.round() as i32);
            Strip {
                source: Rect { x: 0, y: cut(i), w: from.w, h: cut(i + 1) - cut(i) },
                dest: Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 },
            }
        })
        .collect()
}

/// Full until the last 15 %.
fn opacity(t: f64) -> u8 {
    (255.0 * (1.0 - (t.clamp(0.0, 1.0) - 0.85).max(0.0) / 0.15)).round() as u8
}

fn meet(a: Rect, b: Rect) -> Option<Rect> {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let (w, h) = ((a.x + a.w).min(b.x + b.w) - x, (a.y + a.h).min(b.y + b.h) - y);
    (w > 0 && h > 0).then_some(Rect { x, y, w, h })
}

/// `r` moved, and cut when it is too large, so that it lies inside `area`.
fn inside(r: Rect, area: Rect) -> Rect {
    let (w, h) = (r.w.clamp(1, area.w.max(1)), r.h.clamp(1, area.h.max(1)));
    Rect { x: r.x.clamp(area.x, area.x + area.w.max(1) - w), y: r.y.clamp(area.y, area.y + area.h.max(1) - h), w, h }
}

/// The part of the picture (`size`) of the window `frame` that shows what is in `seen`.
fn picture_part(frame: Rect, seen: Rect, size: (i32, i32)) -> Rect {
    let x = |v: i32| (v as i64 * size.0 as i64 / frame.w.max(1) as i64) as i32;
    let y = |v: i32| (v as i64 * size.1 as i64 / frame.h.max(1) as i64) as i32;
    let (l, t) = (x(seen.x - frame.x), y(seen.y - frame.y));
    Rect { x: l, y: t, w: x(seen.x - frame.x + seen.w) - l, h: y(seen.y - frame.y + seen.h) - t }
}

/// Windows remembers the place of a minimised window with its invisible borders; the picture is without them.
fn trim(placed: Rect, size: (i32, i32)) -> Rect {
    let (dx, dy) = (placed.w - size.0, placed.h - size.1);
    if !(0..=48).contains(&dx) || !(0..=48).contains(&dy) {
        return placed;
    }
    Rect { x: placed.x + dx / 2, y: placed.y, w: size.0, h: size.1 }
}

fn covers(a: Rect, b: Rect) -> bool {
    a.x <= b.x && a.y <= b.y && a.x + a.w >= b.x + b.w && a.y + a.h >= b.y + b.h
}

// ---------------------------------------------------------------- Windows' own minimise animation

/// Windows' switch for its own animation. A trait, so that tests never touch the real one.
pub trait Animation {
    fn get(&self) -> Option<i32>;
    fn set(&self, value: i32) -> bool;
    /// The user has chosen to have no such animation: it must never be switched on.
    fn unwanted(&self) -> bool;
}

/// The real switch. Only for this session: nothing is written to the user's profile.
pub struct WindowsAnimation;
impl Animation for WindowsAnimation {
    fn get(&self) -> Option<i32> {
        let mut info = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: 0 };
        let r = unsafe { SystemParametersInfoW(SPI_GETANIMATION, info.cbSize, Some((&raw mut info).cast()), Default::default()) };
        r.is_ok().then_some(info.iMinAnimate)
    }
    fn set(&self, value: i32) -> bool {
        let mut info = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: value };
        unsafe { SystemParametersInfoW(SPI_SETANIMATION, info.cbSize, Some((&raw mut info).cast()), Default::default()) }.is_ok()
    }
    fn unwanted(&self) -> bool {
        chosen_off(reduced(), profile_value().as_deref())
    }
}

/// The user's own choice: no animations at all, or only none for minimising ("0" in the profile, which we never write).
fn chosen_off(reduced: bool, profile: Option<&str>) -> bool {
    reduced || profile.is_some_and(|v| v.trim() == "0")
}

fn profile_value() -> Option<String> {
    let mut buf = [0u16; 16];
    let mut size = size_of_val(&buf) as u32;
    let (key, name) = (w!("Control Panel\\Desktop\\WindowMetrics"), w!("MinAnimate"));
    let to = Some(buf.as_mut_ptr().cast());
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_SZ, None, to, Some(&mut size)) }.ok().ok()?;
    Some(sys::from_wide(&buf))
}

/// Switch Windows' animation off. The marker with the former value is written first, so that a crash can be undone.
/// Nothing is changed and no marker is written when it is off already.
pub fn animation_off(marker: &Path, windows: &impl Animation) -> Result<(), String> {
    let before = windows.get().ok_or("cannot read the minimise animation")?;
    if before == 0 || windows.unwanted() {
        return Ok(());
    }
    std::fs::write(marker, before.to_string()).map_err(|e| format!("no marker for the minimise animation: {e}"))?;
    if windows.set(0) {
        return Ok(());
    }
    let _ = std::fs::remove_file(marker);
    Err("cannot switch the minimise animation off".into())
}

/// Put back what `animation_off` changed, in this run or in one that crashed. Does nothing without a marker.
/// When it fails the marker stays, and the next start tries again.
pub fn animation_back(marker: &Path, windows: &impl Animation) -> Result<(), String> {
    let text = match std::fs::read(marker) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("cannot read the marker of the minimise animation: {e}")),
    };
    // A damaged marker still says that we switched it off.
    let before = text.trim().parse().ok().filter(|v| *v != 0).unwrap_or(1);
    // On again already (a new session), or the user has chosen to have it off: theirs to decide.
    if !windows.unwanted() {
        let now = windows.get().ok_or("cannot read the minimise animation")?;
        if now == 0 && !windows.set(before) {
            return Err("cannot put the minimise animation back".into());
        }
    }
    std::fs::remove_file(marker).map_err(|e| format!("the marker of the minimise animation stays: {e}"))
}

fn reduced() -> bool {
    let mut on = BOOL(1);
    let r = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), Default::default()) };
    r.is_ok() && !on.as_bool()
}

// ---------------------------------------------------------------- guards

struct Thumb(isize);
impl Drop for Thumb {
    fn drop(&mut self) {
        let _ = unsafe { DwmUnregisterThumbnail(self.0) };
    }
}

fn edges(r: Rect) -> RECT {
    RECT { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h }
}

fn from_edges(r: RECT) -> Rect {
    Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
}

/// The picture of one window, once per strip.
struct Picture {
    thumbs: Vec<Thumb>,
    size: (i32, i32),
}
impl Picture {
    fn new(overlay: HWND, window: HWND) -> Option<Picture> {
        let mut thumbs = Vec::with_capacity(STRIPS as usize);
        for _ in 0..STRIPS {
            thumbs.push(Thumb(unsafe { DwmRegisterThumbnail(overlay, window) }.ok()?));
        }
        let size = unsafe { DwmQueryThumbnailSourceSize(thumbs.first()?.0) }.ok()?;
        (size.cx > 0 && size.cy > 0).then_some(Picture { thumbs, size: (size.cx, size.cy) })
    }

    /// `part`: what of the picture belongs to `from`. `corner`: the overlay's top left corner on the screen.
    fn draw(&self, from: Rect, to: Rect, part: Rect, corner: (i32, i32), t: f64) -> Option<()> {
        let strips = strips(from, to, t);
        let y = |v: i32| part.y + (v as i64 * part.h as i64 / from.h.max(1) as i64) as i32;
        for (i, thumb) in self.thumbs.iter().enumerate() {
            let mut p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_VISIBLE, ..Default::default() };
            if let Some(s) = strips.get(i) {
                let (y0, y1) = (y(s.source.y), y(s.source.y + s.source.h));
                if s.dest.w > 0 && s.dest.h > 0 && y1 > y0 {
                    p.dwFlags |= DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY;
                    p.rcDestination = edges(Rect { x: s.dest.x - corner.0, y: s.dest.y - corner.1, ..s.dest });
                    p.rcSource = RECT { left: part.x, top: y0, right: part.x + part.w, bottom: y1 };
                    p.opacity = opacity(t);
                    p.fVisible = true.into();
                }
            }
            unsafe { DwmUpdateThumbnailProperties(thumb.0, &p) }.ok()?;
        }
        Some(())
    }
}

/// How the overlay's own ground is made invisible.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Ground {
    /// The window has no surface of its own at all.
    #[default]
    None,
    /// A black surface whose alpha counts: black drawn by GDI has alpha 0.
    Alpha,
    /// A black surface, black being the colour that is left out.
    Key,
}

const CLASS: PCWSTR = w!("MacIntoPcGenie");
/// Tells the taskbar that a window over the whole monitor is not a full-screen program.
const NOT_FULLSCREEN: PCWSTR = w!("NonRudeHWND");
const WM_POUR: u32 = WM_APP + 1;

struct Overlay(HWND);
impl Overlay {
    fn new(ground: Ground) -> Result<Overlay, String> {
        let failed = |e: windows::core::Error| format!("no window for the genie: {e}");
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None).map_err(failed)?.into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(on_message),
                hInstance: instance,
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassW(&class); // fails when an earlier start did it already; if it matters the next call tells
            let mut ex = WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            if ground == Ground::None {
                ex |= WS_EX_NOREDIRECTIONBITMAP;
            }
            let h = CreateWindowExW(ex, CLASS, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(instance), None).map_err(failed)?;
            let overlay = Overlay(h);
            let how = if ground == Ground::Key { LWA_COLORKEY } else { LWA_ALPHA };
            SetLayeredWindowAttributes(h, COLORREF(0), 255, how).map_err(failed)?;
            if ground == Ground::Alpha {
                let nothing = CreateRectRgn(0, 0, -1, -1);
                let blur = DWM_BLURBEHIND {
                    dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
                    fEnable: true.into(),
                    hRgnBlur: nothing,
                    ..Default::default()
                };
                let r = DwmEnableBlurBehindWindow(h, &blur);
                let _ = DeleteObject(nothing.into());
                r.map_err(failed)?;
            }
            let _ = SetPropW(h, NOT_FULLSCREEN, Some(HANDLE(1 as _)));
            Ok(overlay)
        }
    }
}
impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            let _ = RemovePropW(self.0, NOT_FULLSCREEN);
            let _ = DestroyWindow(self.0);
        }
    }
}

fn cloak(h: HWND, on: bool) {
    let on = BOOL::from(on);
    let _ = unsafe { DwmSetWindowAttribute(h, DWMWA_CLOAK, (&raw const on).cast(), size_of::<BOOL>() as u32) };
}

/// The overlay is visible exactly as long as this lives.
/// Should our thread hang, a second one makes the overlay invisible: cloaking needs no answer from the thread that owns it.
struct Shown {
    overlay: HWND,
    alive: Option<Sender<()>>,
    guard: Option<JoinHandle<()>>,
}
impl Shown {
    fn new(overlay: HWND, place: Rect) -> Option<Shown> {
        let (alive, end) = channel::<()>();
        let raw = sys::raw(overlay);
        let guard = std::thread::Builder::new().name("genie limit".into()).spawn(move || {
            if end.recv_timeout(LIMIT) == Err(RecvTimeoutError::Timeout) {
                cloak(sys::hwnd(raw), true);
            }
        });
        let shown = Shown { overlay, alive: Some(alive), guard: Some(guard.ok()?) };
        cloak(overlay, false);
        let flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW;
        unsafe { SetWindowPos(overlay, Some(HWND_TOPMOST), place.x, place.y, place.w, place.h, flags) }.ok()?;
        Some(shown)
    }
}
impl Drop for Shown {
    fn drop(&mut self) {
        let _ = unsafe { ShowWindow(self.overlay, SW_HIDE) };
        self.alive = None; // ends the guard
        if let Some(guard) = self.guard.take() {
            let _ = guard.join();
        }
    }
}

// ---------------------------------------------------------------- the thread

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Way {
    /// Into the icon.
    In,
    /// Out of the icon.
    Out,
}

struct Job {
    hwnd: i64,
    way: Way,
    /// Told when the picture has arrived; dropped when nothing was shown.
    done: Option<Sender<()>>,
}

#[derive(Default)]
struct Shared {
    /// Only the newest wish counts: a new one ends the old at once.
    next: Mutex<Option<Job>>,
    overlay: AtomicI64,
}
impl Shared {
    fn next(&self) -> MutexGuard<'_, Option<Job>> {
        self.next.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn ask(&self, job: Job) -> bool {
        *self.next() = Some(job);
        let overlay = sys::hwnd(self.overlay.load(SeqCst));
        let sent = !overlay.is_invalid() && unsafe { PostMessageW(Some(overlay), WM_POUR, WPARAM(0), LPARAM(0)) }.is_ok();
        if !sent {
            *self.next() = None;
        }
        sent
    }
}

type Goal = Box<dyn Fn(i64) -> Option<Rect> + Send>;

struct Actor {
    overlay: Overlay,
    shared: Arc<Shared>,
    goal: Goal,
    busy: Cell<bool>,
    /// Where windows were: a minimised one can no longer be asked, and Windows does not tell where a snapped one stood.
    frames: RefCell<HashMap<i64, Rect>>,
}

thread_local! {
    static ACTOR: RefCell<Option<Rc<Actor>>> = const { RefCell::new(None) };
}

fn actor() -> Option<Rc<Actor>> {
    ACTOR.try_with(|a| a.try_borrow().ok().and_then(|a| a.clone())).ok().flatten()
}

fn iconic(h: HWND) -> bool {
    unsafe { IsIconic(h) }.as_bool()
}

/// The visible frame of a window that is not minimised.
fn live_frame(h: HWND) -> Option<Rect> {
    if iconic(h) {
        return None;
    }
    let mut r = RECT::default();
    unsafe { DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32) }.ok()?;
    Some(from_edges(r)).filter(|r| r.w > 0 && r.h > 0)
}

/// The place Windows remembers for a window, and whether it is (or will again be) maximized.
fn placement(h: HWND) -> Option<(Rect, bool)> {
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe { GetWindowPlacement(h, &mut p) }.ok()?;
    let zoomed = p.showCmd == SW_SHOWMAXIMIZED.0 as u32 || p.flags.contains(WPF_RESTORETOMAXIMIZED);
    Some((from_edges(p.rcNormalPosition), zoomed))
}

/// Not over a game or a presentation, not over a remote connection, not when the user wants no animations.
fn welcome() -> bool {
    let state = unsafe { SHQueryUserNotificationState() };
    !reduced()
        && unsafe { GetSystemMetrics(SM_REMOTESESSION) } == 0
        && !state.is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE)
        && !windows_list::fullscreen_in_front()
}

impl Actor {
    fn remember(&self, h: HWND) {
        let Some(frame) = live_frame(h) else { return };
        let mut frames = self.frames.borrow_mut();
        if frames.len() > 200 {
            frames.retain(|&raw, _| sys::is_window(sys::hwnd(raw)));
        }
        frames.insert(sys::raw(h), frame);
    }

    fn frame(&self, h: HWND, size: (i32, i32)) -> Option<Rect> {
        if let Some(frame) = live_frame(h) {
            return Some(frame);
        }
        if let Some(frame) = self.frames.borrow().get(&sys::raw(h)) {
            return Some(*frame);
        }
        let (placed, zoomed) = placement(h)?;
        let (monitor, work) = sys::monitor_rects(unsafe { MonitorFromRect(&edges(placed), MONITOR_DEFAULTTONEAREST) })?;
        if zoomed {
            return Some(from_edges(work));
        }
        // These coordinates count from the work area, not from the monitor.
        let placed = Rect { x: placed.x + work.left - monitor.left, y: placed.y + work.top - monitor.top, ..placed };
        Some(trim(placed, size))
    }

    /// One wish after the other. A wish that comes while one is shown ends that one.
    fn work(&self) {
        if self.busy.replace(true) {
            return;
        }
        loop {
            let job = self.shared.next().take();
            let Some(job) = job else { break };
            let _ = catch_unwind(AssertUnwindSafe(|| self.play(job)));
        }
        self.busy.set(false);
    }

    /// `None` as soon as anything is not as it should be: every guard cleans up behind itself.
    fn play(&self, job: Job) -> Option<()> {
        let h = sys::hwnd(job.hwnd);
        if !welcome() || (job.way == Way::Out && !iconic(h)) {
            return None;
        }
        let primary = sys::primary();
        let monitor = from_edges(sys::monitor_rects(primary)?.0);
        let picture = Picture::new(self.overlay.0, h)?;
        let frame = self.frame(h, picture.size)?;
        let full_screen = covers(frame, monitor) && !placement(h)?.1;
        if full_screen || unsafe { MonitorFromRect(&edges(frame), MONITOR_DEFAULTTONEAREST) } != primary {
            return None;
        }
        let from = meet(frame, monitor)?;
        let to = inside((self.goal)(job.hwnd)?, monitor);
        let part = picture_part(frame, from, picture.size);
        let draw = |t| picture.draw(from, to, part, (monitor.x, monitor.y), t);
        let (first, last, length) = match job.way {
            Way::In => (0.0, 1.0, POUR_IN),
            Way::Out => (1.0, 0.0, POUR_OUT),
        };

        draw(first)?;
        let _shown = Shown::new(self.overlay.0, monitor)?; // made after the picture, so hidden before that is released
        let begin = Instant::now();
        loop {
            let t = begin.elapsed().as_secs_f64() / length.as_secs_f64();
            draw(lerp(first, last, t.min(1.0)))?;
            self.beat()?;
            if t >= 1.0 {
                break;
            }
        }
        if let Some(done) = &job.done {
            let _ = done.send(());
        }
        if job.way == Way::Out {
            // Now the real window is restored. Until it is there the picture stands in for it.
            while iconic(h) && begin.elapsed() < POUR_OUT + Duration::from_millis(300) {
                self.beat()?;
            }
            self.beat()?;
            self.beat()?;
        }
        Some(())
    }

    /// Wait for the next picture of the screen and take the mail. `None`: stop here.
    fn beat(&self) -> Option<()> {
        if unsafe { DwmFlush() }.is_err() {
            std::thread::sleep(Duration::from_millis(8));
        }
        let mut msg = MSG::default();
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            if msg.message == WM_QUIT {
                unsafe { PostQuitMessage(0) }; // the loop outside must see it too
                return None;
            }
            unsafe { DispatchMessageW(&msg) };
        }
        self.shared.next().is_none().then_some(())
    }
}

unsafe extern "system" fn on_message(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_POUR => {
            if let Some(actor) = actor() {
                actor.work();
            }
            LRESULT(0)
        }
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, event: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    // First and cheapest: carets and the mouse pointer make most of the noise.
    if object != OBJID_WINDOW.0 || child != CHILDID_SELF as i32 || h.is_invalid() {
        return;
    }
    let _ = catch_unwind(|| {
        let Some(actor) = actor() else { return };
        if event == EVENT_SYSTEM_MINIMIZESTART {
            if windows_list::is_app_kind(h) {
                actor.shared.ask(Job { hwnd: sys::raw(h), way: Way::In, done: None });
            }
        } else if h == unsafe { GetForegroundWindow() } {
            actor.remember(h);
        }
    });
}

/// Everything the thread owns, given back in this order when it ends.
struct Setup {
    hooks: Vec<HWINEVENTHOOK>,
    shared: Arc<Shared>,
    _pixels: sys::PhysicalPixels,
}
impl Drop for Setup {
    fn drop(&mut self) {
        for &hook in &self.hooks {
            let _ = unsafe { UnhookWinEvent(hook) };
        }
        self.shared.overlay.store(0, SeqCst);
        *self.shared.next() = None; // whoever waits hears that nothing comes
        let actor = ACTOR.try_with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.take()));
        drop(actor); // and with it the overlay
    }
}

fn set_up(shared: Arc<Shared>, goal: Goal, ground: Ground) -> Result<Setup, String> {
    let mut setup = Setup { hooks: Vec::new(), shared: shared.clone(), _pixels: sys::PhysicalPixels::enter() };
    let overlay = Overlay::new(ground)?;
    shared.overlay.store(sys::raw(overlay.0), SeqCst);
    let actor = Rc::new(Actor { overlay, shared, goal, busy: Cell::new(false), frames: RefCell::default() });
    for h in windows_list::top_level() {
        if windows_list::is_app_kind(h) {
            actor.remember(h);
        }
    }
    ACTOR.with(|a| *a.borrow_mut() = Some(actor));
    // Not without our own process: the Finder pours into the Dock too. `is_app_kind` leaves out our bars and popups.
    let how = WINEVENT_OUTOFCONTEXT;
    for (first, last) in [
        (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
        (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
    ] {
        let hook = unsafe { SetWinEventHook(first, last, None, Some(on_event), 0, 0, how) };
        if hook.is_invalid() {
            return Err(format!("cannot watch windows being minimised ({first:#x})"));
        }
        setup.hooks.push(hook);
    }
    Ok(setup)
}

/// Watches windows being minimised. Dropping it, or `stop`, ends a running effect at once and removes everything.
pub struct Genie {
    /// Taken by the first `stop`.
    stop: Mutex<Option<pump::Stop>>,
    shared: Arc<Shared>,
}

/// `goal` says where the icon of a window is on the screen, `None`: no effect for that window.
/// It is called on the thread of the effect and must not wait for whoever calls `stop`.
pub fn start(ground: Ground, goal: impl Fn(i64) -> Option<Rect> + Send + 'static) -> Result<Genie, String> {
    let shared = Arc::new(Shared::default());
    let theirs = shared.clone();
    let stop = pump::spawn("genie", move || set_up(theirs, Box::new(goal), ground))?;
    Ok(Genie { stop: Mutex::new(Some(stop)), shared })
}

/// Do `work` on a thread of its own and wait for it, but not longer than `limit`. False: it goes on without us.
fn within(limit: Duration, work: impl FnOnce() + Send + 'static) -> bool {
    let (done, end) = channel();
    let helper = std::thread::Builder::new().name("genie end".into()).spawn(move || {
        work();
        let _ = done.send(());
    });
    helper.is_ok() && end.recv_timeout(limit).is_ok()
}

impl Genie {
    /// Show the effect for one window and wait until the picture has arrived. False: nothing was shown.
    /// For `Way::Out` call this while the window is still minimised and restore it right after.
    pub fn pour(&self, hwnd: i64, way: Way) -> bool {
        let (done, arrived) = channel();
        self.shared.ask(Job { hwnd, way, done: Some(done) }) && arrived.recv_timeout(LIMIT).is_ok()
    }

    /// Waits for the thread, but at most 1 s: it may hang inside Windows, and that must not keep the caller from quitting.
    /// False: it did not end in time. A second call has nothing left to do.
    pub fn stop(&self) -> bool {
        let stop = self.stop.lock().unwrap_or_else(PoisonError::into_inner).take();
        stop.is_none_or(|stop| within(LIMIT, stop))
    }
}
impl Drop for Genie {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect { x: 0, y: 0, w: 1920, h: 1080 };
    const WINDOW: Rect = Rect { x: 300, y: 120, w: 1100, h: 700 };
    const ICON: Rect = Rect { x: 1210, y: 1005, w: 54, h: 54 };

    /// In the middle, the whole screen, beside the icon, maximized, with few rows.
    fn cases() -> Vec<(Rect, Rect)> {
        let r = |x, y, w, h| Rect { x, y, w, h };
        vec![
            (WINDOW, ICON),
            (r(0, 0, 1920, 1080), r(930, 1076, 60, 4)),
            (r(1500, 640, 420, 380), r(400, 1005, 54, 54)),
            (r(0, 34, 1920, 960), ICON),
            (r(600, 200, 300, 61), ICON),
        ]
    }

    fn moments() -> impl Iterator<Item = f64> {
        (0..=200).map(|i| i as f64 / 200.0)
    }

    #[test]
    fn at_first_it_is_exactly_the_window() {
        for (from, to) in cases() {
            let list = strips(from, to, 0.0);
            for s in &list {
                assert_eq!(s.dest, Rect { x: from.x, y: from.y + s.source.y, w: from.w, h: s.source.h });
            }
            assert_eq!(list.iter().map(|s| s.source.h).sum::<i32>(), from.h);
            assert!((60..=90).contains(&list.len()), "{}", list.len());
        }
    }

    #[test]
    fn at_the_end_everything_is_inside_the_icon() {
        for (from, to) in cases() {
            let list = strips(from, to, 1.0);
            assert!(list.iter().all(|s| covers(to, s.dest)), "{from:?}");
            assert_eq!(list.iter().map(|s| s.dest.h).sum::<i32>(), to.h, "and fills it");
        }
    }

    #[test]
    fn no_gaps_and_nothing_twice() {
        for (from, to) in cases() {
            for t in moments() {
                for pair in strips(from, to, t).windows(2) {
                    assert_eq!(pair[0].dest.y + pair[0].dest.h, pair[1].dest.y);
                    assert_eq!(pair[0].source.y + pair[0].source.h, pair[1].source.y);
                    assert!(pair[0].dest.h >= 0 && pair[0].source.h > 0);
                }
            }
        }
    }

    #[test]
    fn it_only_ever_goes_down_and_gets_narrower() {
        for (from, to) in cases() {
            let mut before = strips(from, to, 0.0);
            let mut light = opacity(0.0);
            for t in moments() {
                let now = strips(from, to, t);
                for (a, b) in before.iter().zip(&now) {
                    // One pixel: the two sides are rounded each for itself.
                    assert!(b.dest.y >= a.dest.y && b.dest.w <= a.dest.w + 1, "{from:?} at {t}: {a:?} {b:?}");
                }
                assert!(opacity(t) <= light);
                (before, light) = (now, opacity(t));
            }
        }
    }

    #[test]
    fn nothing_leaves_the_monitor() {
        for (from, to) in cases() {
            for t in moments() {
                assert!(strips(from, to, t).iter().all(|s| covers(SCREEN, s.dest)), "{from:?} at {t}");
            }
        }
    }

    #[test]
    fn first_the_lower_edge_then_the_rest() {
        let list = strips(WINDOW, ICON, 0.45);
        let (top, bottom) = (list[0].dest, list[list.len() - 1].dest);
        assert!(top.w > WINDOW.w * 9 / 10 && top.y < WINDOW.y + 110, "the top has hardly moved: {top:?}");
        assert!(bottom.w == ICON.w && bottom.y + bottom.h == ICON.y + ICON.h, "the lower edge has arrived: {bottom:?}");
        assert!(list.windows(2).all(|p| p[1].dest.w <= p[0].dest.w), "a funnel");
    }

    #[test]
    fn it_fades_only_at_the_end() {
        assert_eq!([0.0, 0.5, 0.85, 1.0].map(opacity), [255, 255, 255, 0]);
        assert!((120..136).contains(&opacity(0.925)));
    }

    #[test]
    fn a_window_partly_off_the_screen_shows_the_right_part() {
        let frame = Rect { x: -200, y: 500, w: 1000, h: 800 };
        let seen = meet(frame, SCREEN).unwrap();
        assert_eq!(seen, Rect { x: 0, y: 500, w: 800, h: 580 });
        assert_eq!(picture_part(frame, seen, (1000, 800)), Rect { x: 200, y: 0, w: 800, h: 580 });
        assert_eq!(picture_part(frame, seen, (500, 400)), Rect { x: 100, y: 0, w: 400, h: 290 });
        assert_eq!(meet(Rect { x: 1920, ..frame }, SCREEN), None);
    }

    #[test]
    fn goals_are_kept_on_the_monitor_and_invisible_borders_are_taken_off() {
        assert_eq!(inside(Rect { x: 1900, y: 1070, w: 54, h: 54 }, SCREEN), Rect { x: 1866, y: 1026, w: 54, h: 54 });
        assert_eq!(inside(Rect { x: 5, y: 5, w: 0, h: -3 }, SCREEN), Rect { x: 5, y: 5, w: 1, h: 1 });
        let placed = Rect { x: 93, y: 100, w: 814, h: 607 };
        assert_eq!(trim(placed, (800, 600)), Rect { x: 100, y: 100, w: 800, h: 600 });
        assert_eq!(trim(placed, (160, 30)), placed, "not a picture of the whole window");
    }

    #[test]
    fn without_an_overlay_no_wish_waits() {
        let shared = Shared::default();
        let (done, arrived) = channel();
        assert!(!shared.ask(Job { hwnd: 5, way: Way::In, done: Some(done) }));
        assert!(shared.next().is_none() && arrived.recv().is_err(), "whoever waits hears at once that nothing comes");
    }

    #[test]
    fn a_thread_that_hangs_does_not_hold_up_whoever_stops_it() {
        let (free, held) = channel::<()>();
        let held = Mutex::new(held);
        let hang: pump::Stop = Box::new(move || {
            let _ = held.lock().unwrap().recv(); // until the end of the test
        });
        let genie = Genie { stop: Mutex::new(Some(hang)), shared: Arc::default() };
        let begin = Instant::now();
        assert!(!genie.stop());
        assert!((LIMIT..LIMIT * 3).contains(&begin.elapsed()), "{:?}", begin.elapsed());
        let begin = Instant::now();
        assert!(genie.stop());
        drop(genie);
        assert!(begin.elapsed() < LIMIT / 2, "waited for once only");
        drop(free);
        assert!(within(LIMIT, || {}));
    }

    // ---- the marker

    struct Fake {
        value: Cell<i32>,
        obeys: Cell<bool>,
        unwanted: Cell<bool>,
        sets: RefCell<Vec<i32>>,
    }
    fn fake(value: i32) -> Fake {
        Fake { value: Cell::new(value), obeys: Cell::new(true), unwanted: Cell::new(false), sets: RefCell::default() }
    }
    impl Animation for Fake {
        fn get(&self) -> Option<i32> {
            Some(self.value.get())
        }
        fn set(&self, value: i32) -> bool {
            self.sets.borrow_mut().push(value);
            if self.obeys.get() {
                self.value.set(value);
            }
            self.obeys.get()
        }
        fn unwanted(&self) -> bool {
            self.unwanted.get()
        }
    }

    struct Folder(std::path::PathBuf);
    impl Folder {
        fn new(name: &str) -> Folder {
            let dir = std::env::temp_dir().join(format!("mac_into_pc-genie-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Folder(dir)
        }
        fn marker(&self) -> std::path::PathBuf {
            self.0.join("marker")
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_animation_is_put_back_exactly_once() {
        let (dir, windows) = (Folder::new("once"), fake(1));
        animation_back(&dir.marker(), &windows).unwrap();
        assert!(windows.sets.borrow().is_empty(), "nothing to put back at a first start");
        animation_off(&dir.marker(), &windows).unwrap();
        assert_eq!(std::fs::read_to_string(dir.marker()).unwrap(), "1");
        for _ in 0..3 {
            animation_back(&dir.marker(), &windows).unwrap(); // stop, exit, and the next start
        }
        assert_eq!(*windows.sets.borrow(), [0, 1]);
        assert!(!dir.marker().exists());
    }

    #[test]
    fn an_animation_that_was_off_stays_off() {
        let (dir, windows) = (Folder::new("off"), fake(0));
        animation_off(&dir.marker(), &windows).unwrap();
        animation_back(&dir.marker(), &windows).unwrap();
        assert!(windows.sets.borrow().is_empty() && !dir.marker().exists());
    }

    #[test]
    fn what_changed_in_between_is_respected() {
        let dir = Folder::new("between");
        for (now, unwanted) in [(1, false), (0, true)] {
            let windows = fake(1);
            animation_off(&dir.marker(), &windows).unwrap();
            windows.value.set(now);
            windows.unwanted.set(unwanted);
            animation_back(&dir.marker(), &windows).unwrap();
            assert_eq!(*windows.sets.borrow(), [0], "only our own switching off");
            assert!(!dir.marker().exists());
        }
    }

    #[test]
    fn the_users_own_choice() {
        assert!(chosen_off(false, Some("0")) && chosen_off(false, Some(" 0 ")) && chosen_off(true, Some("1")) && chosen_off(true, None));
        assert!(!chosen_off(false, Some("1")) && !chosen_off(false, None) && !chosen_off(false, Some("")));
    }

    #[test]
    fn a_damaged_marker_is_used_once_and_never_against_the_user() {
        let dir = Folder::new("damaged");
        for bytes in [&[0xff, 0xfe, 0x00, 0x80][..], b"", b"0", b"???"] {
            for (unwanted, sets) in [(false, &[1][..]), (true, &[])] {
                let windows = fake(0);
                windows.unwanted.set(unwanted);
                std::fs::write(dir.marker(), bytes).unwrap();
                animation_back(&dir.marker(), &windows).unwrap();
                assert!(!dir.marker().exists());
                animation_back(&dir.marker(), &windows).unwrap();
                assert_eq!(*windows.sets.borrow(), sets, "{bytes:?}");
            }
        }
    }

    #[test]
    fn a_failure_never_leaves_a_wrong_marker() {
        let (dir, windows) = (Folder::new("fail"), fake(1));
        windows.obeys.set(false);
        assert!(animation_off(&dir.marker(), &windows).is_err());
        assert!(!dir.marker().exists(), "not switched off, so nothing to put back");
        windows.obeys.set(true);
        animation_off(&dir.marker(), &windows).unwrap();
        windows.obeys.set(false);
        assert!(animation_back(&dir.marker(), &windows).is_err());
        assert!(dir.marker().exists(), "tried again at the next start");
        windows.obeys.set(true);
        std::fs::write(dir.marker(), "???").unwrap();
        animation_back(&dir.marker(), &windows).unwrap();
        assert_eq!(windows.value.get(), 1);
        assert!(animation_off(&dir.0.join("no such folder").join("marker"), &windows).is_err());
        assert_eq!(windows.value.get(), 1, "without a marker nothing is switched off");
    }

    /// `test -p vt-win genie::tests::print -- --ignored --nocapture`: five moments, to draw them.
    #[test]
    #[ignore = "prints numbers for a picture"]
    fn print() {
        for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
            for s in strips(WINDOW, ICON, t) {
                println!("STRIP {t} {} {} {} {}", s.dest.x, s.dest.y, s.dest.w, s.dest.h);
            }
        }
    }
}
