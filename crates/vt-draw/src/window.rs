//! A window that is a sheet of pixels, with a thread and a message loop of its own.
use crate::canvas::{Kit, Surface};
use crate::names::{Act, Ear, Event, Name, Tree, WM_ACT, WM_NAMES};
use crate::{Canvas, R};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::SeqCst};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, OnceLock};
use windows::core::{Error, HSTRING, PCWSTR};
use windows::Win32::Foundation::{D2DERR_RECREATE_TARGET, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{MonitorFromRect, ScreenToClient, AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::UiaRect;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, GetFocus, GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::*;

/// x and y in css px from the upper left corner of the window. button: 0 left, 1 middle, 2 right.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    Move { x: f32, y: f32 },
    /// The mouse is no longer over anything of the window.
    Leave,
    Down { x: f32, y: f32, button: u8, double: bool, ctrl: bool, shift: bool },
    Up { x: f32, y: f32, button: u8 },
    /// by: steps of the wheel, positive toward the user (the content goes up), as `deltaY`. A touch pad gives small parts of a step.
    Wheel { x: f32, y: f32, by: f32 },
    /// Only for a focusable window. vk: the virtual key of Windows.
    Key { vk: u16, ctrl: bool, shift: bool, alt: bool },
    Text(char),
    /// Another window took the keys or the captured mouse: what was held is no longer held.
    Lost,
}

/// What stands in a window. All of it is called on the thread of the window; nothing slow in here. A panic is caught and the window stays.
pub trait Face: 'static {
    type Msg: Send + 'static;
    /// Draws everything that lies in `c.part()`; that part is empty (transparent) before. `now`: milliseconds, see `now()`. Being called does not mean that
    /// the picture is seen: that says `Sheet::shown_once`. While no picture can be made it goes on being called for one pixel, so that what moves comes to its end.
    /// True: once more with the next picture of the screen, the same part.
    fn paint(&mut self, c: &mut Canvas, now: f64) -> bool;
    fn input(&mut self, i: Input, s: &Sheet<Self::Msg>);
    /// What came through `Sheet::send`.
    fn told(&mut self, m: Self::Msg, s: &Sheet<Self::Msg>);
    /// Every raw message of the window, before the kit. Some(x): x is the answer and the kit does nothing.
    fn message(&mut self, _m: u32, _w: usize, _l: isize, _s: &Sheet<Self::Msg>) -> Option<isize> { None }
    /// What a screen reader reads: everything one can see and press, in the order in which it is read, with the words of the pages. Asked only when
    /// somebody asks the window, and then only once for each change. A name with the id 0 says what the window itself is.
    fn names(&self) -> Vec<Name> { vec![] }
    /// Something was asked of the element with this number. False: the kit clicks its middle, as the mouse would; that is right for nearly everything.
    fn act(&mut self, _id: u64, _a: Act, _s: &Sheet<Self::Msg>) -> bool { false }
}

/// through: the mouse never sees the window. focusable: only then it can have the keys.
#[derive(Clone, Copy, Debug)]
pub struct Look2 { pub title: &'static str, pub topmost: bool, pub through: bool, pub focusable: bool, pub class: &'static str }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cursor { #[default] Arrow, Hand, Text, SizeX, SizeY, Move }

/// The window from outside: any thread may use it, nothing waits. After `close` everything is without effect.
pub struct Sheet<M>(Arc<Shared<M>>);
impl<M> Clone for Sheet<M> { fn clone(&self) -> Self { Sheet(self.0.clone()) } }
/// unseen: of a test, never on the screen.
struct Shared<M> { thread: u32, unseen: bool, hwnd: AtomicIsize, scale: AtomicU32, woken: AtomicBool, want: Mutex<Want>, inbox: Mutex<VecDeque<M>>, later: Mutex<Vec<(f64, M)>>,
    /// A whole picture is on the screen; and who wants to be told of it.
    seen: AtomicBool, asking: Mutex<Vec<M>>, ear: Arc<Ear> }
/// What was asked for and is not done yet.
#[derive(Default)]
struct Want { place: Option<Place>, show: Option<bool>, all: bool, parts: Vec<R>, capture: Option<bool>, cursor: Option<Cursor>, alpha: Option<f32>, lean: Option<bool>, close: bool, events: Vec<Event> }
type Place = (i32, i32, i32, i32);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }
const WM_WAKE: u32 = WM_APP + 77;
const WM_AGAIN: u32 = WM_APP + 78;
/// Every window of the kit, on whatever thread.
static ALL: Mutex<Vec<isize>> = Mutex::new(vec![]);
/// The colours of the screen are others now: all draw themselves anew.
pub(crate) fn all_again() { for h in lock(&ALL).clone() { unsafe { let _ = PostMessageW(Some(HWND(h as _)), WM_AGAIN, WPARAM(0), LPARAM(0)); } } }

impl<M: Send + 'static> Sheet<M> {
    pub fn hwnd(&self) -> isize { self.0.hwnd.load(SeqCst) }
    fn want(&self, f: impl FnOnce(&mut Want)) { f(&mut lock(&self.0.want)); self.wake(); }
    fn wake(&self) {
        let h = self.hwnd();
        if h == 0 || self.0.woken.swap(true, SeqCst) { return; }
        // A full queue: the next one asks again.
        if unsafe { PostMessageW(Some(HWND(h as _)), WM_WAKE, WPARAM(0), LPARAM(0)) }.is_err() { self.0.woken.store(false, SeqCst); }
    }
    /// Physical px. A new size and the next picture come together; without another size nothing is drawn.
    pub fn place(&self, x: i32, y: i32, w: i32, h: i32) { self.want(|q| q.place = Some((x, y, w.max(1), h.max(1)))); }
    /// Pixels of the screen for one css px, where the window is (or was last placed).
    pub fn scale(&self) -> f32 { f32::from_bits(self.0.scale.load(SeqCst)) }
    /// A hidden window draws nothing; it draws once before it comes.
    pub fn show(&self, on: bool) { self.want(|q| q.show = Some(on)); }
    /// True when a whole picture has really reached the screen since the window was last shown. `show` alone does not say that: the first picture takes its
    /// time, and when memory is short it comes seconds later. False again once it is hidden.
    pub fn shown_once(&self) -> bool { self.0.seen.load(SeqCst) }
    /// `m` comes as soon as `shown_once` is true, at once when it is already. Once for each call.
    pub fn once_shown(&self, m: M) {
        if self.hwnd() == 0 { return; }
        lock(&self.0.asking).push(m);
        self.wake();
    }
    pub fn redraw(&self) { self.want(|q| q.all = true); }
    /// Only this part, css px. Several parts far from each other are drawn each for itself.
    pub fn redraw_part(&self, r: R) { self.want(|q| if !q.all { q.parts.push(r) }); }
    pub fn send(&self, m: M) {
        if self.hwnd() == 0 { return; }
        lock(&self.0.inbox).push_back(m);
        self.wake();
    }
    /// The same, `ms` milliseconds from now. A thread that only waits for this sleeps.
    pub fn after(&self, ms: f64, m: M) {
        if self.hwnd() == 0 { return; }
        lock(&self.0.later).push((now() + ms, m));
        self.wake();
    }
    /// While true the mouse comes here also from outside the window. While a button is held it does so by itself.
    pub fn capture(&self, on: bool) { self.want(|q| q.capture = Some(on)); }
    pub fn cursor(&self, c: Cursor) { self.want(|q| q.cursor = Some(c)); }
    /// The whole window so dense, 0 to 1, without drawing it again: for fading in and out.
    pub fn alpha(&self, k: f32) { self.want(|q| q.alpha = Some(k.clamp(0., 1.))); }
    /// True: the sheet of pixels is given back 2 s after the last picture, as with large windows. For what draws seldom.
    pub fn lean(&self, on: bool) { self.want(|q| q.lean = Some(on)); }
    pub fn close(&self) { self.want(|q| q.close = true); }
    /// For a screen reader; without one nothing happens, and no name is made.
    pub(crate) fn tell_reader(&self, e: Event) { if crate::names::reader() { self.want(|q| q.events.push(e)); } }
    /// A further window on the thread of this one: both share the loop, Direct2D and all that is kept. Only from that thread: out of `input`, `told`
    /// or `make`. It lives on when this one is closed.
    pub fn beside<F: Face>(&self, l: Look2, make: impl FnOnce(&Sheet<F::Msg>) -> F + Send + 'static) -> Result<Sheet<F::Msg>, String> {
        if unsafe { GetCurrentThreadId() } != self.0.thread { return Err(format!("{} was asked for on another thread.", l.title)); }
        build(l, self.0.unseen, make)
    }
}

/// A new window, not yet shown. `make` runs on its thread. Comes back when both are there.
pub fn open<F: Face>(l: Look2, make: impl FnOnce(&Sheet<F::Msg>) -> F + Send + 'static) -> Result<Sheet<F::Msg>, String> { start(l, false, make) }

/// For tests: a window that never comes to the screen and is in no list (message-only). It gets all messages, and `names` can be read from it.
pub fn open_unseen<F: Face>(l: Look2, make: impl FnOnce(&Sheet<F::Msg>) -> F + Send + 'static) -> Result<Sheet<F::Msg>, String> { start(l, true, make) }

pub(crate) fn start<F: Face>(l: Look2, unseen: bool, make: impl FnOnce(&Sheet<F::Msg>) -> F + Send + 'static) -> Result<Sheet<F::Msg>, String> {
    let (tell, told) = mpsc::sync_channel(1);
    let first = move || {
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); }
        let made = build(l, unseen, make);
        let ok = made.is_ok();
        let _ = tell.send(made);
        if ok { run(); }
        Kit::forget();
    };
    std::thread::Builder::new().name(l.class.into()).spawn(first).map_err(|e| e.to_string())?;
    told.recv().map_err(|_| format!("{} could not start.", l.title))?
}

thread_local! { static WINDOWS: RefCell<Vec<Rc<dyn Acts>>> = const { RefCell::new(vec![]) }; }

/// Makes a window and its face on this thread.
fn build<F: Face>(l: Look2, unseen: bool, make: impl FnOnce(&Sheet<F::Msg>) -> F) -> Result<Sheet<F::Msg>, String> {
    let h = window(&l, unseen).map_err(|e| format!("A window could not be made: {e}"))?;
    let place = (0, 0, 1, 1);
    let sheet = Sheet(Arc::new(Shared {
        thread: unsafe { GetCurrentThreadId() }, unseen, hwnd: AtomicIsize::new(h.0 as isize), scale: AtomicU32::new(scale_at(place).to_bits()), woken: AtomicBool::new(false), want: Mutex::default(), inbox: Mutex::default(), later: Mutex::default(),
        seen: AtomicBool::new(false), asking: Mutex::default(), ear: Ear::new(h.0 as isize),
    }));
    let Ok(face) = catch_unwind(AssertUnwindSafe(|| make(&sheet))) else {
        unsafe { let _ = DestroyWindow(h); }
        return Err(format!("{} could not start.", l.title));
    };
    let w: Rc<dyn Acts> = Rc::new(Win { h, look: l, sheet: sheet.clone(), face: RefCell::new(face), late: RefCell::default(), now: RefCell::new(Now { place, alpha: 1., ..Default::default() }), end: Cell::new(false), keyed: Cell::new(false), here: Cell::new(None) });
    // Freed with WM_DESTROY.
    unsafe { SetWindowLongPtrW(h, GWLP_USERDATA, Box::into_raw(Box::new(w.clone())) as isize); }
    WINDOWS.with(|all| all.borrow_mut().push(w));
    lock(&ALL).push(h.0 as isize);
    Ok(sheet)
}

/// The loop of a thread, for all its windows. One turn is one picture of the screen, however many of them move.
fn run() {
    let mut m = MSG::default();
    let (mut turn, mut owed) = (f64::MIN, false);
    loop {
        while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
            if m.message == WM_QUIT { WINDOWS.with(|all| all.borrow().clone()).iter().for_each(|w| w.close()); break; }
            unsafe { let _ = TranslateMessage(&m); DispatchMessageW(&m); }
        }
        let all = WINDOWS.with(|all| all.borrow().clone());
        for w in &all { w.catch_up(); }
        let ready = |all: &[Rc<dyn Acts>]| all.iter().filter(|w| w.ready()).cloned().collect::<Vec<_>>();
        let mut now_ = ready(&all);
        let gone = WINDOWS.with(|all| { let mut all = all.borrow_mut(); let (stay, gone) = all.drain(..).partition(|w| !w.ended()); *all = stay; gone });
        for w in &gone { w.gone(); }
        // Their faces go here, and a fault in one of them must not take the others along.
        let left = !gone.is_empty();
        let _ = catch_unwind(AssertUnwindSafe(move || { drop(all); drop(gone); }));
        if left && WINDOWS.with(|all| all.borrow().is_empty()) { return; }
        if !now_.is_empty() {
            // Not more often than the screen shows it.
            if now() - turn < 20. { pace(turn); }
            turn = now();
            now_.retain(|w| !w.ended());
            for w in &now_ { w.draw(turn); }
            continue;
        }
        // Nothing to do: sleep until something comes, or until memory can be given back.
        let all = WINDOWS.with(|all| all.borrow().clone());
        let mut wait = f64::INFINITY;
        for w in &all { if let Some(ms) = w.due() { wait = wait.min(ms.max(0.)); } match w.rest() { Rest::Never => {} Rest::In(ms) => wait = wait.min(ms), Rest::Now => owed = true } }
        if owed {
            // What was made for the sheets goes too, once no window of this thread has drawn for a while.
            let ms = turn + REST_MS - now();
            if ms <= 0. { owed = false; if let Ok(k) = Kit::here() { k.drop_target(); } } else { wait = wait.min(ms); }
        }
        drop(all);
        let wait = if wait.is_finite() { wait.ceil().max(1.) as u32 } else { u32::MAX };
        unsafe { MsgWaitForMultipleObjectsEx(None, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE); }
    }
}
enum Rest { Never, In(f64), Now }

/// Called on each thread that makes a window, before it does.
pub static ON_THREAD: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

fn window(l: &Look2, unseen: bool) -> Result<HWND, Error> { unsafe {
    if let Some(f) = ON_THREAD.get() { f(); }
    let (i, class) = (GetModuleHandleW(None)?, HSTRING::from(l.class));
    // Fails when it is there already: then it is the same one.
    RegisterClassW(&WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc_), hInstance: i.into(), lpszClassName: PCWSTR(class.as_ptr()), ..Default::default() });
    let mut ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW;
    if l.topmost { ex |= WS_EX_TOPMOST; }
    if l.through { ex |= WS_EX_TRANSPARENT; }
    if !l.focusable { ex |= WS_EX_NOACTIVATE; }
    if unseen { ex = WS_EX_NOACTIVATE; } // a message-only window cannot be layered
    CreateWindowExW(ex, &class, &HSTRING::from(l.title), WS_POPUP, 0, 0, 1, 1, unseen.then_some(HWND_MESSAGE), None, Some(i.into()), None)
} }
unsafe extern "system" fn proc_(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let me = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Rc<dyn Acts>;
    // A clone: the window may end while this runs.
    let me = (!me.is_null()).then(|| (*me).clone());
    // A panic must not go through Windows.
    let done = me.and_then(|w_| catch_unwind(AssertUnwindSafe(|| w_.act(m, w, l))).unwrap_or(None));
    done.map_or_else(|| DefWindowProcW(h, m, w, l), LRESULT)
}
pub(crate) fn scale_at((x, y, w, h): (i32, i32, i32, i32)) -> f32 {
    let (mut dx, mut dy) = (96, 96);
    unsafe {
        let m = MonitorFromRect(&RECT { left: x, top: y, right: x + w, bottom: y + h }, MONITOR_DEFAULTTONEAREST);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    }
    dx.max(48) as f32 / 96.
}

/// A window as its thread sees it.
trait Acts {
    fn act(&self, m: u32, w: WPARAM, l: LPARAM) -> Option<isize>;
    /// What came while the face was busy.
    fn catch_up(&self);
    /// Does what was asked for. True: a picture is wanted.
    fn ready(&self) -> bool;
    fn draw(&self, t: f64);
    fn rest(&self) -> Rest;
    /// Milliseconds until a delayed message is due.
    fn due(&self) -> Option<f64>;
    fn close(&self);
    fn ended(&self) -> bool;
    fn gone(&self);
}
struct Win<F: Face> { h: HWND, look: Look2, sheet: Sheet<F::Msg>, face: RefCell<F>, late: RefCell<VecDeque<Input>>, now: RefCell<Now>, end: Cell<bool>,
    /// A key came, and the element that had the keys after the last one: for a screen reader.
    keyed: Cell<bool>, here: Cell<Option<u64>> }
/// How the window is at present.
#[derive(Default)]
struct Now {
    place: Place, shown: bool, lean: bool, alpha: f32, paper: Option<Surface>, dirty: Dirty,
    /// What the last picture covered, when the face wants it once more.
    again: Dirty,
    drawn: f64,
    /// So many pictures in a row did not come; the next try is not before `hold`, and `beat` is the next turn of the face without a picture.
    bad: u32, hold: f64, beat: Option<f64>, lost: bool,
    /// When the first whole picture was given to Windows: it is seen a turn of the screen later.
    fresh: Option<f64>,
    inside: bool, last: Option<(i32, i32)>, held: u8, caught: bool, cursor: Cursor, half: u16,
}
/// A sheet larger than this is given back when nothing was drawn for a while; and it is drawn in strips of this size.
const LARGE: i64 = 1_500_000;
const STRIP: i32 = 1_000_000;
const REST_MS: f64 = 2000.;
/// After a picture that did not come: when the next one is tried. From the last one on always so.
const TRIES: [f64; 6] = [250., 500., 1000., 2000., 4000., 8000.];
/// Meanwhile the face gets its turns so often.
const BEAT: f64 = 33.;
/// So long a picture is under way to the eye: two turns of a screen with 60 pictures a second.
const SEEN: f64 = 34.;

impl<F: Face> Win<F> {
    fn face<T>(&self, what: &str, f: impl FnOnce(&mut F) -> T) -> Option<T> {
        // Busy: the face called something that let Windows call us. That may not go into the face a second time.
        let mut face = self.face.try_borrow_mut().ok()?;
        let done = catch_unwind(AssertUnwindSafe(|| f(&mut face))).map_err(|_| fault(&format!("{}: a fault while it {what}; the window stays", self.look.title))).ok();
        // Whatever it was, the names may be others now.
        self.sheet.0.ear.stir();
        done
    }
    fn input(&self, i: Input) { self.late.borrow_mut().push_back(i); self.inputs(); }
    /// Makes the list of names. While the face is busy the last one counts.
    fn names(&self) {
        let ear = &self.sheet.0.ear;
        let turn = ear.turn();
        let all = { let Ok(face) = self.face.try_borrow() else { return }; catch_unwind(AssertUnwindSafe(|| face.names())) };
        let all = all.unwrap_or_else(|_| { fault(&format!("{}: a fault while it said its names; the window stays", self.look.title)); vec![] });
        let (p, shown) = { let n = self.now.borrow(); (n.place, n.shown) };
        let k = f64::from(self.sheet.scale());
        let to = |r: R| UiaRect { left: f64::from(p.0) + f64::from(r.x) * k, top: f64::from(p.1) + f64::from(r.y) * k, width: f64::from(r.w) * k, height: f64::from(r.h) * k };
        let whole = UiaRect { left: p.0.into(), top: p.1.into(), width: p.2.into(), height: p.3.into() };
        ear.keep(turn, Tree::new(all, self.look.title, whole, shown, to));
    }
    /// The keys may be on another element now, and a reader that asked before wants to hear of it. Only in a window that has the keys: a menu tells itself.
    fn keys_moved(&self) {
        let ear = &self.sheet.0.ear;
        if !self.keyed.replace(false) || !ear.asked() || self.end.get() || unsafe { GetFocus() } != self.h || !crate::names::reader() { return; }
        self.names();
        let here = ear.here();
        if self.here.replace(here) != here { if let Some(id) = here { ear.tell(Event::Here(id)); } }
    }
    /// What a screen reader asked for.
    fn asked(&self) {
        if self.face.try_borrow_mut().is_err() { return; } // `catch_up` comes back to it
        for (id, a) in self.sheet.0.ear.todo() {
            if self.end.get() { return; }
            if self.face("did what a reader asked", |f| f.act(id, a, &self.sheet)) != Some(false) { continue; }
            let Some(Some(n)) = self.face("said its names", |f| f.names().into_iter().find(|n| n.id == id && !n.off && n.r.w > 0. && n.r.h > 0.)) else { continue };
            // The way of the mouse: there, down, up. So all that a click asks or refuses stays the same.
            let (x, y) = match a { Act::Set(k) => (n.r.x + n.r.w * k.clamp(0., 1.), n.r.mid().1), _ => n.r.mid() };
            let button = if a == Act::Menu { 2 } else { 0 };
            self.input(Input::Move { x, y });
            let twice = a == Act::Press && n.chosen.is_some();
            for double in if twice { &[false, true][..] } else { &[false][..] } {
                self.input(Input::Down { x, y, button, double: *double, ctrl: false, shift: false });
                self.input(Input::Up { x, y, button });
            }
            // The mouse itself is elsewhere.
            if !self.now.borrow().inside { self.input(Input::Leave); }
        }
    }
    fn inputs(&self) {
        while self.face.try_borrow_mut().is_ok() {
            let Some(i) = self.late.borrow_mut().pop_front() else { return };
            self.face("took an input", |f| f.input(i, &self.sheet));
        }
    }
    fn woken(&self) {
        self.sheet.0.woken.store(false, SeqCst);
        if self.face.try_borrow_mut().is_err() { return; } // `catch_up` comes back to it
        let (t, mut due) = (now(), vec![]);
        { let mut l = lock(&self.sheet.0.later); let mut i = 0; while i < l.len() { if l[i].0 <= t { due.push(l.remove(i)); } else { i += 1; } } }
        due.sort_by(|a, b| a.0.total_cmp(&b.0));
        lock(&self.sheet.0.inbox).extend(due.into_iter().map(|d| d.1));
        // As many as there are now: one that sends to itself must not keep the window busy.
        let all = lock(&self.sheet.0.inbox).len();
        for _ in 0..all {
            let m = lock(&self.sheet.0.inbox).pop_front();
            if let Some(m) = m { self.face("took a message", |f| f.told(m, &self.sheet)); }
        }
    }
    /// Does what was asked for. No lock and no borrow is held while Windows is called: it may call us back.
    fn settle(&self) {
        let q = std::mem::take(&mut *lock(&self.sheet.0.want));
        if q.close { self.end.set(true); unsafe { let _ = DestroyWindow(self.h); } return; }
        if q.place.is_some() || q.show.is_some() { self.sheet.0.ear.stir(); }
        if !q.events.is_empty() { self.names(); for e in q.events { self.sheet.0.ear.tell(e); } }
        if let Some(on) = q.capture {
            self.now.borrow_mut().caught = on;
            unsafe { if on { SetCapture(self.h); } else if GetCapture() == self.h && self.now.borrow().held == 0 { let _ = ReleaseCapture(); } }
        }
        let mut moved = None;
        let mut hide = false;
        {
            let mut n = self.now.borrow_mut();
            if let Some(c) = q.cursor { n.cursor = c; }
            if let Some(on) = q.lean { n.lean = on; }
            if let Some(p) = q.place {
                let was = std::mem::replace(&mut n.place, p);
                if (was.2, was.3) != (p.2, p.3) { n.paper = None; n.dirty.whole(p.2, p.3); } else if (was.0, was.1) != (p.0, p.1) { moved = Some(p); }
                self.rescale(&mut n);
            }
            if q.all { let p = n.place; n.dirty.whole(p.2, p.3); }
            if n.bad > 0 && (q.all || !q.parts.is_empty()) { n.beat = Some(now()); }
            let k = self.sheet.scale();
            for r in q.parts { let p = n.place; n.dirty.add(r, k, p.2, p.3); }
            if let Some(a) = q.alpha { if a != n.alpha { n.alpha = a; if n.shown && (n.dirty.is_empty() || n.bad > 0) { self.fade(&n); } } }
            match q.show {
                Some(true) if !n.shown => { n.shown = true; n.hold = 0.; let p = n.place; n.dirty.whole(p.2, p.3); }
                Some(false) if n.shown => { n.shown = false; n.fresh = None; self.sheet.0.seen.store(false, SeqCst); n.again = Dirty::default(); n.drawn = now(); hide = true; }
                _ => {}
            }
            // With a picture to come both go together. When none can be made the window goes alone.
            if n.shown && !n.dirty.is_empty() && n.bad == 0 { moved = None; }
        }
        unsafe {
            if hide { let _ = ShowWindow(self.h, SW_HIDE); }
            if let Some((x, y, ..)) = moved { let _ = SetWindowPos(self.h, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER); }
        }
    }
    fn rescale(&self, n: &mut Now) {
        let k = scale_at(n.place);
        if k.to_bits() != self.sheet.0.scale.swap(k.to_bits(), SeqCst) { n.dirty.whole(n.place.2, n.place.3); }
    }
    fn paint(&self, t: f64) {
        let (parts, whole, kit) = {
            let mut n = self.now.borrow_mut();
            let (.., w, h) = n.place;
            n.drawn = t;
            if n.paper.is_none() {
                // The first picture on a new sheet fills all of it; on one that was given back only the part that is needed.
                match Surface::new(w, h) { Ok(p) => n.paper = Some(p), Err(e) => { drop(n); return self.failed(&e); } }
            }
            let kit = match Kit::here() { Ok(k) => k, Err(e) => { drop(n); return self.failed(&e); } };
            let parts = std::mem::take(&mut n.dirty).0;
            let whole = parts.first() == Some(&RECT { left: 0, top: 0, right: w, bottom: h });
            (parts, whole, kit)
        };
        // The sheet is taken out while the face draws: the face may cause a call that needs `now`.
        let Some(paper) = self.now.borrow_mut().paper.take() else { return };
        let k = self.sheet.scale();
        let mut more = Dirty::default();
        let mut bad = None;
        for r in &parts {
            let high = (STRIP / (r.right - r.left).max(1)).max(64);
            let mut top = r.top;
            while top < r.bottom && bad.is_none() {
                let low = if r.bottom - top <= high * 3 / 2 { r.bottom } else { top + high };
                let strip = RECT { top, bottom: low, ..*r };
                match kit.paint(&paper, strip, k, true, |c| self.face("drew", |f| f.paint(c, t))) {
                    Ok(again) => if again == Some(true) { more.join(*r); },
                    Err(e) => bad = Some(e),
                }
                top = low;
            }
        }
        let mut n = self.now.borrow_mut();
        // Meanwhile another size was asked for: that picture comes at once.
        if (paper.w, paper.h) != (n.place.2, n.place.3) { return; }
        if let Some(e) = bad { for r in parts { n.dirty.join(r); } drop(n); return self.failed(&e); }
        let ok = parts.iter().all(|r| self.update(&n, &paper, (!whole).then_some(r)));
        n.paper = Some(paper);
        if !ok { let e = Error::from_thread(); drop(n); return self.failed(&e); }
        n.again = more;
        let again = std::mem::take(&mut n.bad) > 0;
        (n.hold, n.beat, n.lost) = (0., None, false);
        // The first picture after `show` is always a whole one.
        if !self.sheet.shown_once() { n.fresh.get_or_insert(now()); }
        drop(n);
        if again { fault(&format!("{}: pictures can be drawn again", self.look.title)); }
        if !self.sheet.0.unseen && !unsafe { IsWindowVisible(self.h) }.as_bool() { unsafe { let _ = ShowWindow(self.h, SW_SHOWNOACTIVATE); } }
    }
    fn update(&self, n: &Now, paper: &Surface, part: Option<&RECT>) -> bool {
        if self.sheet.0.unseen { return true; }
        let (at, size, blend) = (POINT { x: n.place.0, y: n.place.1 }, SIZE { cx: n.place.2, cy: n.place.3 }, blend(n.alpha));
        let from = POINT::default();
        let i = UPDATELAYEREDWINDOWINFO {
            cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32, pptDst: &at, psize: &size, hdcSrc: paper.dc, pptSrc: &from, pblend: &blend, dwFlags: ULW_ALPHA,
            prcDirty: part.map_or(std::ptr::null(), |r| r), ..Default::default()
        };
        unsafe { UpdateLayeredWindowIndirect(self.h, &i) }.as_bool()
    }
    /// Only how dense the window is.
    fn fade(&self, n: &Now) {
        let i = UPDATELAYEREDWINDOWINFO { cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32, pblend: &blend(n.alpha), dwFlags: ULW_ALPHA, ..Default::default() };
        let _ = unsafe { UpdateLayeredWindowIndirect(self.h, &i) };
    }
    /// A picture that did not come. It stays wanted, all of it, and is tried again until it is there.
    fn failed(&self, e: &Error) {
        Kit::here().map(|k| k.drop_target()).ok();
        let mut n = self.now.borrow_mut();
        n.paper = None;
        let p = n.place;
        n.dirty.whole(p.2, p.3);
        // The target of Direct2D may be lost at any time and is made anew at once: no fault, unless that happens again and again.
        if e.code() == D2DERR_RECREATE_TARGET && !std::mem::replace(&mut n.lost, true) { return; }
        let t = now();
        n.hold = t + TRIES[(n.bad as usize).min(TRIES.len() - 1)];
        n.beat = Some(t);
        n.bad += 1;
        let first = n.bad == 1;
        drop(n);
        if first { fault(&format!("{}: a picture could not be drawn and is tried again: {e}", self.look.title)); }
    }
    /// The turn of the face while no picture can be made: its movements go on, fade the window and end, on a spare sheet of one pixel that nobody sees.
    fn beat(&self) {
        let t = now();
        { let mut n = self.now.borrow_mut(); if !n.shown || n.bad == 0 || n.beat.is_none_or(|b| t < b) { return; } n.beat = None; }
        let (Ok(kit), Ok(spare)) = (Kit::here(), Surface::new(1, 1)) else { return };
        let again = kit.paint(&spare, RECT { left: 0, top: 0, right: 1, bottom: 1 }, self.sheet.scale(), true, |c| self.face("drew", |f| f.paint(c, t)));
        if let Ok(Some(true)) = again { self.now.borrow_mut().beat = Some(t + BEAT); }
    }
    /// Tells who asked that a whole picture is on the screen.
    fn seen(&self) {
        let there = self.now.borrow_mut().fresh.take_if(|f| now() >= *f + SEEN).is_some();
        if there { self.sheet.0.seen.store(true, SeqCst); }
        if !self.sheet.shown_once() { return; }
        let all = std::mem::take(&mut *lock(&self.sheet.0.asking));
        lock(&self.sheet.0.inbox).extend(all);
    }
    fn at(&self, l: LPARAM) -> (f32, f32) { let k = self.sheet.scale(); ((l.0 & 0xffff) as i16 as f32 / k, (l.0 >> 16 & 0xffff) as i16 as f32 / k) }
    fn down(&self, l: LPARAM, button: u8, double: bool) {
        { let mut n = self.now.borrow_mut(); n.held |= 1 << button; }
        unsafe { SetCapture(self.h); }
        let (x, y) = self.at(l);
        self.input(Input::Down { x, y, button, double, ctrl: key(VK_CONTROL.0), shift: key(VK_SHIFT.0) });
    }
    fn up(&self, l: LPARAM, button: u8) {
        let free = { let mut n = self.now.borrow_mut(); n.held &= !(1 << button); n.held == 0 && !n.caught };
        if free { unsafe { let _ = ReleaseCapture(); } }
        let (x, y) = self.at(l);
        self.input(Input::Up { x, y, button });
    }
}
fn key(vk: u16) -> bool { unsafe { GetKeyState(vk as i32) < 0 } }
fn blend(alpha: f32) -> BLENDFUNCTION { BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: (alpha * 255.).round() as u8, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() } }
/// Waits for the next picture of the screen. With the screen off Windows does not wait: then a pause of our own.
fn pace(since: f64) {
    let ok = unsafe { DwmFlush() }.is_ok();
    if !ok || now() - since < 3. { std::thread::sleep(std::time::Duration::from_millis(6)); }
}

impl<F: Face> Acts for Win<F> {
    fn catch_up(&self) { self.seen(); self.inputs(); self.asked(); self.woken(); self.beat(); self.keys_moved(); }
    fn ready(&self) -> bool {
        self.settle();
        let mut n = self.now.borrow_mut();
        for r in std::mem::take(&mut n.again).0 { n.dirty.join(r); }
        !self.end.get() && n.shown && !n.dirty.is_empty() && now() >= n.hold
    }
    fn draw(&self, t: f64) { self.paint(t); }
    /// Gives the sheet back when it is not needed now.
    fn rest(&self) -> Rest {
        let mut n = self.now.borrow_mut();
        let large = n.place.2 as i64 * n.place.3 as i64 > LARGE;
        if n.paper.is_none() || (n.shown && !large && !n.lean) { return Rest::Never; }
        let left = n.drawn + REST_MS - now();
        if left > 0. { return Rest::In(left); }
        n.paper = None;
        Rest::Now
    }
    fn due(&self) -> Option<f64> {
        let t = now();
        let later = lock(&self.sheet.0.later).iter().map(|l| l.0).reduce(f64::min);
        let n = self.now.borrow();
        let (tries, beat) = if n.shown && n.bad > 0 { (Some(n.hold), n.beat) } else { (None, None) };
        [later, tries, beat, n.fresh.map(|f| f + SEEN)].into_iter().flatten().reduce(f64::min).map(|at| at - t)
    }
    fn close(&self) { self.sheet.close(); }
    fn ended(&self) -> bool { self.end.get() }
    fn gone(&self) {
        self.sheet.0.hwnd.store(0, SeqCst);
        let old = (std::mem::take(&mut *lock(&self.sheet.0.inbox)), std::mem::take(&mut *lock(&self.sheet.0.want)), std::mem::take(&mut *lock(&self.sheet.0.later)), std::mem::take(&mut *lock(&self.sheet.0.asking)));
        self.sheet.0.seen.store(false, SeqCst);
        drop(old);
    }
    fn act(&self, m: u32, w: WPARAM, l: LPARAM) -> Option<isize> {
        match m {
            WM_WAKE => { self.woken(); return Some(0); }
            WM_NAMES => { self.names(); return Some(0); }
            WM_ACT => { self.asked(); return Some(0); }
            WM_KEYDOWN | WM_SYSKEYDOWN | WM_CHAR | WM_SETFOCUS => self.keyed.set(true),
            WM_GETOBJECT => if let Some(r) = self.sheet.0.ear.answer(w, l) { return Some(r.0); },
            _ => {}
        }
        if m == WM_AGAIN { let mut n = self.now.borrow_mut(); let p = n.place; n.dirty.whole(p.2, p.3); return Some(0); }
        // Most of them say nothing to a face, and the questions of a reader come with some that are written nowhere. Only these can change what there is.
        let news = m >= WM_APP || matches!(m, WM_TIMER | WM_COMMAND | WM_SETTINGCHANGE | WM_SYSCOLORCHANGE | WM_THEMECHANGED | WM_TIMECHANGE | WM_DISPLAYCHANGE | WM_DPICHANGED | WM_POWERBROADCAST | WM_SETFOCUS | WM_KILLFOCUS);
        let asks = (!news).then(|| self.sheet.0.ear.turn());
        if let Some(Some(x)) = self.face("took a message of Windows", |f| f.message(m, w.0, l.0, &self.sheet)) { return Some(x); }
        if let Some(t) = asks { self.sheet.0.ear.calm(t); }
        match m {
            WM_MOUSEMOVE => {
                let p = ((l.0 & 0xffff) as i16 as i32, (l.0 >> 16 & 0xffff) as i16 as i32);
                let new = {
                    let mut n = self.now.borrow_mut();
                    if !n.inside {
                        let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.h, dwHoverTime: 0 };
                        n.inside = unsafe { TrackMouseEvent(&mut t) }.is_ok();
                    }
                    // Windows also tells of a mouse that rests, when a window comes or goes under it.
                    n.last.replace(p) != Some(p)
                };
                if new { let (x, y) = self.at(l); self.input(Input::Move { x, y }); }
            }
            WM_MOUSELEAVE => { { let mut n = self.now.borrow_mut(); n.inside = false; n.last = None; } self.input(Input::Leave); }
            WM_LBUTTONDOWN => self.down(l, 0, false), WM_LBUTTONDBLCLK => self.down(l, 0, true), WM_LBUTTONUP => self.up(l, 0),
            WM_MBUTTONDOWN => self.down(l, 1, false), WM_MBUTTONDBLCLK => self.down(l, 1, true), WM_MBUTTONUP => self.up(l, 1),
            WM_RBUTTONDOWN => self.down(l, 2, false), WM_RBUTTONDBLCLK => self.down(l, 2, true), WM_RBUTTONUP => self.up(l, 2),
            WM_CAPTURECHANGED if l.0 != self.h.0 as isize => {
                let lost = { let mut n = self.now.borrow_mut(); let was = n.held != 0 || n.caught; n.held = 0; n.caught = false; was };
                if lost { self.input(Input::Lost); }
            }
            WM_MOUSEWHEEL => {
                let mut p = POINT { x: (l.0 & 0xffff) as i16 as i32, y: (l.0 >> 16 & 0xffff) as i16 as i32 };
                unsafe { let _ = ScreenToClient(self.h, &mut p); }
                let k = self.sheet.scale();
                self.input(Input::Wheel { x: p.x as f32 / k, y: p.y as f32 / k, by: -((w.0 >> 16) as i16 as f32) / 120. });
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                self.input(Input::Key { vk: w.0 as u16, ctrl: key(VK_CONTROL.0), shift: key(VK_SHIFT.0), alt: key(VK_MENU.0) });
                if m == WM_SYSKEYDOWN { return None; }
            }
            WM_CHAR => {
                // A sign outside of the first 65536 comes in two halves.
                let unit = w.0 as u16;
                let first = std::mem::replace(&mut self.now.borrow_mut().half, if (0xd800..0xdc00).contains(&unit) { unit } else { 0 });
                let both = [first, unit];
                let c = char::decode_utf16(both[usize::from(first == 0)..].iter().copied()).next().and_then(Result::ok);
                if let Some(c) = c { self.input(Input::Text(c)); }
            }
            WM_KILLFOCUS => self.input(Input::Lost),
            WM_SETCURSOR if (l.0 & 0xffff) as u32 == HTCLIENT => {
                let c = match self.now.borrow().cursor { Cursor::Arrow => IDC_ARROW, Cursor::Hand => IDC_HAND, Cursor::Text => IDC_IBEAM, Cursor::SizeX => IDC_SIZEWE, Cursor::SizeY => IDC_SIZENS, Cursor::Move => IDC_SIZEALL };
                unsafe { SetCursor(LoadCursorW(None, c).ok()); }
                return Some(1);
            }
            WM_MOUSEACTIVATE if !self.look.focusable => return Some(MA_NOACTIVATE as isize),
            WM_DPICHANGED | WM_DISPLAYCHANGE => { if m == WM_DISPLAYCHANGE { crate::screen::again(); } let mut n = self.now.borrow_mut(); self.rescale(&mut n); let p = n.place; n.dirty.whole(p.2, p.3); }
            WM_ERASEBKGND => return Some(1),
            // Alt+F4 and the like: only `close` ends the window.
            WM_CLOSE => {}
            WM_DESTROY => {
                self.end.set(true);
                lock(&ALL).retain(|h| *h != self.h.0 as isize);
                self.sheet.0.ear.end();
                let me = unsafe { SetWindowLongPtrW(self.h, GWLP_USERDATA, 0) } as *mut Rc<dyn Acts>;
                // Whoever called this holds a clone.
                if !me.is_null() { drop(unsafe { Box::from_raw(me) }); }
                return None;
            }
            _ => return None,
        }
        Some(0)
    }
}

/// The places that have to be drawn anew, in pixels. Those that touch are one.
#[derive(Default, Clone, Debug, PartialEq)]
struct Dirty(Vec<RECT>);
impl Dirty {
    fn is_empty(&self) -> bool { self.0.is_empty() }
    fn whole(&mut self, w: i32, h: i32) { self.0 = vec![RECT { left: 0, top: 0, right: w, bottom: h }]; }
    fn add(&mut self, r: R, k: f32, w: i32, h: i32) {
        // One pixel more on each side: soft edges reach into the next pixel.
        let p = RECT { left: ((r.x * k).floor() as i32 - 1).max(0), top: ((r.y * k).floor() as i32 - 1).max(0), right: ((r.right() * k).ceil() as i32 + 1).min(w), bottom: ((r.bottom() * k).ceil() as i32 + 1).min(h) };
        if p.right > p.left && p.bottom > p.top { self.join(p); }
    }
    fn join(&mut self, mut p: RECT) {
        const MOST: usize = 4;
        while let Some(i) = self.0.iter().position(|o| o.left <= p.right && p.left <= o.right && o.top <= p.bottom && p.top <= o.bottom) { p = both(p, self.0.swap_remove(i)); }
        self.0.push(p);
        if self.0.len() > MOST { let all = self.0.drain(..).reduce(both); self.0.extend(all); }
    }
}
fn both(a: RECT, b: RECT) -> RECT { RECT { left: a.left.min(b.left), top: a.top.min(b.top), right: a.right.max(b.right), bottom: a.bottom.max(b.bottom) } }

/// Milliseconds since the start of the program, as `performance.now()`.
pub fn now() -> f64 {
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() * 1000.
}

/// Where a caught panic and other faults are told; without it on stderr.
pub fn on_fault(f: fn(&str)) { let _ = FAULT.set(f); }
static FAULT: OnceLock<fn(&str)> = OnceLock::new();
pub(crate) fn fault(s: &str) { match FAULT.get() { Some(f) => f(s), None => eprintln!("vt-draw: {s}") } }

#[cfg(test)]
mod tests {
    //! The windows of these tests are message-only: they never come to the screen and are in no list. So all is tested but the last step, the call
    //! that gives the pixels to Windows.
    use super::*;
    use crate::{render, Colour};
    use std::time::Duration;

    #[derive(Debug, PartialEq)]
    enum Saw { Paint(R), In(Input), Told(u32) }
    struct Probe { tell: mpsc::Sender<Saw>, moves: u32 }
    impl Face for Probe {
        type Msg = u32;
        fn paint(&mut self, c: &mut Canvas, _: f64) -> bool {
            let _ = self.tell.send(Saw::Paint(c.part()));
            c.fill(c.part(), 0., Colour::hex(0xff0000));
            if self.moves == 100 { self.moves = 0; panic!("wanted by the test"); }
            self.moves = self.moves.saturating_sub(1);
            self.moves > 0
        }
        fn input(&mut self, i: Input, _: &Sheet<u32>) { let _ = self.tell.send(Saw::In(i)); }
        fn told(&mut self, m: u32, s: &Sheet<u32>) {
            let _ = self.tell.send(Saw::Told(m));
            match m { 1..=99 => { self.moves = m; s.redraw_part(R::new(10., 10., 20., 20.)); } 100 => { self.moves = 100; s.redraw(); } _ => {} }
        }
    }
    const LOOK: Look2 = Look2 { title: "Test", topmost: false, through: false, focusable: false, class: "VtDrawTest" };
    fn probe() -> (Sheet<u32>, mpsc::Receiver<Saw>) {
        let (tell, told) = mpsc::channel();
        (start(LOOK, true, move |_| Probe { tell, moves: 0 }).unwrap(), told)
    }
    fn next(r: &mpsc::Receiver<Saw>) -> Option<Saw> { r.recv_timeout(Duration::from_millis(400)).ok() }
    fn post(s: &Sheet<u32>, m: u32, w: usize, l: isize) { unsafe { PostMessageW(Some(HWND(s.hwnd() as _)), m, WPARAM(w), LPARAM(l)).unwrap(); } }

    #[test]
    fn a_window_draws_what_it_is_asked_for() {
        let (s, r) = probe();
        let k = s.scale();
        s.place(0, 0, 300, 200);
        s.redraw();
        assert_eq!(next(&r), None, "hidden: nothing is drawn");
        s.show(true);
        assert_eq!(next(&r), Some(Saw::Paint(R::new(0., 0., 300. / k, 200. / k))));
        assert_eq!(next(&r), None, "and only once");
        // An animation of three pictures, all of the same small part.
        s.send(3);
        assert_eq!(next(&r), Some(Saw::Told(3)));
        for _ in 0..3 { let Some(Saw::Paint(p)) = next(&r) else { panic!() }; assert!(p.x < 10. && p.right() > 30. && p.w < 25., "{p:?}"); }
        assert_eq!(next(&r), None, "it stops by itself");
        // Later, and in the order in which they are due.
        let t = now();
        s.after(120., 202); s.after(60., 201);
        assert_eq!((next(&r), next(&r)), (Some(Saw::Told(201)), Some(Saw::Told(202))));
        assert!((115. ..250.).contains(&(now() - t)), "{}", now() - t);
        // A fault in a face: the window goes on.
        s.send(100);
        assert_eq!((next(&r), matches!(next(&r), Some(Saw::Paint(_)))), (Some(Saw::Told(100)), true));
        s.send(200);
        assert_eq!(next(&r), Some(Saw::Told(200)));
        let h = s.hwnd();
        s.close();
        std::thread::sleep(Duration::from_millis(200));
        assert!(h != 0 && s.hwnd() == 0);
        s.send(5); s.redraw(); s.show(true); // without effect
        assert_eq!(next(&r), None);
    }

    // ---------- memory is short ----------
    /// Told 1 it says whether it is seen; 2: it fades for 110 ms, and its last turn closes it, as the sheets over the dock do it; any other number: so many pictures fail from now on.
    struct Poor { tell: mpsc::Sender<Told>, goes: Option<(f64, Sheet<u32>)> }
    #[derive(Debug, PartialEq, Clone, Copy)]
    enum Told { Paint(R, f64), Shown(bool) }
    impl Face for Poor {
        type Msg = u32;
        fn paint(&mut self, c: &mut Canvas, t: f64) -> bool { 
            let _ = self.tell.send(Told::Paint(c.part(), t));
            let Some((end, s)) = &self.goes else { return false };
            if t < *end { s.alpha(((end - t) / 110.) as f32); true } else { s.close(); false }
        }
        fn input(&mut self, _: Input, _: &Sheet<u32>) {}
        fn told(&mut self, m: u32, s: &Sheet<u32>) {
            match m {
                1 => { let _ = self.tell.send(Told::Shown(s.shown_once())); }
                2 => { self.goes = Some((now() + 110., s.clone())); s.redraw_part(R::new(0., 0., 1., 1.)); }
                n => { crate::canvas::SHORT.set((n, false)); s.place(0, 0, 500, 300); }
            }
        }
    }
    fn poor(title: &'static str, fail: u32) -> (Sheet<u32>, mpsc::Receiver<Told>) {
        let (tell, told) = mpsc::channel();
        let look = Look2 { title, ..LOOK };
        (start(look, true, move |_| { crate::canvas::SHORT.set((fail, false)); Poor { tell, goes: None } }).unwrap(), told)
    }
    /// Turns of the face without a picture have a part of one pixel.
    fn real(t: &Told) -> bool { matches!(t, Told::Paint(p, _) if p.w > 2.) }
    static LINES: Mutex<Vec<String>> = Mutex::new(vec![]);
    fn lines() -> Vec<String> { lock(&LINES).iter().filter(|l| l.starts_with("Three failures")).cloned().collect() }

    #[test]
    fn after_three_failures_the_whole_picture_comes_by_itself() {
        on_fault(|s| { eprintln!("vt-draw: {s}"); lock(&LINES).push(s.into()); });
        let (s, r) = poor("Three failures", 3);
        let t = now();
        s.place(0, 0, 2000, 1200); s.once_shown(1); s.show(true);
        std::thread::sleep(Duration::from_millis(400));
        // What is asked for meanwhile, however small, does not make the picture smaller.
        s.redraw_part(R::new(10., 10., 20., 20.));
        assert!(!s.shown_once());
        assert_eq!(lines().len(), 1, "one line, not one for each try: {:?}", lines());
        // Tried at once and 0.25, 0.75 and 1.75 s later: the fourth time it works.
        let all: Vec<Told> = std::iter::from_fn(|| r.recv_timeout(Duration::from_millis(2500)).ok()).take_while(|m| *m != Told::Shown(true)).filter(real).collect();
        let Some(Told::Paint(_, when)) = all.first() else { panic!("no picture came") };
        assert!((1700. ..2600.).contains(&(when - t)), "after {} ms", when - t);
        let (mut low, k) = (0., s.scale());
        for m in &all { let Told::Paint(p, _) = m else { continue }; assert_eq!((p.x, p.y), (0., low)); low = p.bottom(); }
        assert!((low - 1200. / k).abs() < 0.01, "all of it: {low}");
        assert!(s.shown_once());
        assert_eq!(lines().len(), 2, "and one when it works again: {:?}", lines());
        // From then on a small part is a small part again.
        s.redraw_part(R::new(10., 10., 20., 20.));
        let Ok(Told::Paint(p, _)) = r.recv_timeout(Duration::from_secs(1)) else { panic!() };
        assert!(p.w < 25. && p.x < 10. && p.right() > 30., "{p:?}");
        s.close();
    }

    #[test]
    fn a_sheet_fades_and_closes_without_pictures() {
        let (s, r) = poor("Fades", u32::MAX);
        s.place(0, 0, 400, 200); s.show(true);
        std::thread::sleep(Duration::from_millis(500)); // between two tries
        let t = now();
        s.send(2);
        let mut turns = 0;
        while let Ok(Told::Paint(p, when)) = r.recv_timeout(Duration::from_millis(300)) { assert!(p.w < 2.); if when > t { turns += 1; } }
        assert!((3..=8).contains(&turns), "{turns} turns");
        assert_eq!(s.hwnd(), 0, "its last turn closed it");
        // Hidden there is nothing to try.
        let (s, r) = poor("Fades", u32::MAX);
        s.place(0, 0, 400, 200); s.show(true);
        std::thread::sleep(Duration::from_millis(50));
        s.show(false);
        std::thread::sleep(Duration::from_millis(50));
        while r.try_recv().is_ok() {}
        assert!(r.recv_timeout(Duration::from_millis(900)).is_err());
        s.close();
    }

    #[test]
    fn a_window_says_when_it_is_seen() {
        let (s, r) = poor("Seen", 0);
        s.place(0, 0, 300, 200);
        assert!(!s.shown_once());
        s.once_shown(1);
        assert!(r.recv_timeout(Duration::from_millis(200)).is_err(), "hidden: nobody sees it");
        s.show(true);
        let (Ok(Told::Paint(_, t)), Ok(Told::Shown(true))) = (r.recv_timeout(Duration::from_secs(1)), r.recv_timeout(Duration::from_secs(1))) else { panic!("first the picture, then the word") };
        assert!(now() - t >= SEEN);
        assert!(s.shown_once());
        s.once_shown(1);
        assert_eq!(r.recv_timeout(Duration::from_millis(200)), Ok(Told::Shown(true)), "at once when it is there already");
        s.show(false);
        std::thread::sleep(Duration::from_millis(60));
        assert!(!s.shown_once());
        // Shown anew while a picture fails: not before that has come.
        s.once_shown(1);
        s.send(1000);
        s.send(1);
        assert_eq!(r.recv_timeout(Duration::from_millis(200)), Ok(Told::Shown(false)));
        s.show(true);
        std::thread::sleep(Duration::from_millis(150));
        assert!(!s.shown_once() && r.try_iter().all(|m| m != Told::Shown(true)));
        s.close();
    }

    #[test]
    fn mouse_and_keys_arrive_in_css_px() {
        // Else Windows converts the places in our messages from the scale of this thread to that of the window.
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); }
        let (s, r) = probe();
        let k = s.scale();
        let at = |x: i32, y: i32| (y << 16 | (x & 0xffff)) as isize;
        post(&s, WM_MOUSEMOVE, 0, at(30, 60)); post(&s, WM_MOUSEMOVE, 0, at(30, 60)); post(&s, WM_LBUTTONDBLCLK, 0, at(-3, 5)); post(&s, WM_LBUTTONUP, 0, at(-3, 5));
        assert_eq!(next(&r), Some(Saw::In(Input::Move { x: 30. / k, y: 60. / k })));
        // The same place again is no move. Windows says at once that the mouse is not here: this window is nowhere.
        let mut got = vec![next(&r), next(&r), next(&r)];
        got.retain(|g| *g != Some(Saw::In(Input::Leave)) && !matches!(g, Some(Saw::In(Input::Move { .. }))) && g.is_some());
        assert!(matches!(got[0], Some(Saw::In(Input::Down { button: 0, double: true, x, .. })) if x < 0.), "{got:?}");
        assert!(matches!(got[1], Some(Saw::In(Input::Up { button: 0, .. }))));
        // U+1F389 in two halves.
        post(&s, WM_CHAR, 0xD83C, 0); post(&s, WM_CHAR, 0xDF89, 0); post(&s, WM_CHAR, 'a' as usize, 0);
        assert_eq!((next(&r), next(&r)), (Some(Saw::In(Input::Text('\u{1F389}'))), Some(Saw::In(Input::Text('a')))));
        s.close();
    }

    #[test]
    fn a_large_window_is_drawn_in_strips_and_rests() {
        let (s, r) = probe();
        s.place(0, 0, 2000, 1200);
        s.show(true);
        let mut high = 0.;
        while let Some(Saw::Paint(p)) = next(&r) { assert_eq!(p.y, high); high = p.bottom(); }
        assert!((high - 1200. / s.scale()).abs() < 0.01);
        s.close();
    }

    /// Opens two more windows out of `told`, and says which thread draws.
    struct Mother { tell: mpsc::Sender<(u32, u32, f64)>, name: u32, left: u32, kids: Vec<Sheet<u32>> }
    impl Face for Mother {
        type Msg = u32;
        fn paint(&mut self, _: &mut Canvas, t: f64) -> bool { let _ = self.tell.send((self.name, unsafe { GetCurrentThreadId() }, t)); self.left = self.left.saturating_sub(1); self.left > 0 }
        fn input(&mut self, _: Input, _: &Sheet<u32>) {}
        fn told(&mut self, m: u32, s: &Sheet<u32>) {
            for name in 1..=m {
                let tell = self.tell.clone();
                let kid = s.beside(LOOK, move |_| Mother { tell, name, left: 5, kids: vec![] }).unwrap();
                kid.place(0, 0, 60, 40); kid.lean(true); kid.show(true);
                self.kids.push(kid);
            }
            if m == 0 { for k in &self.kids { k.close(); } s.close(); }
        }
    }
    #[test]
    fn several_windows_share_a_thread_and_its_turns() {
        let (tell, told) = mpsc::channel();
        let s = start(LOOK, true, move |_| Mother { tell, name: 0, left: 1, kids: vec![] }).unwrap();
        assert!(s.beside(LOOK, |_| -> Mother { unreachable!() }).is_err(), "from another thread");
        s.send(2);
        let mut all = vec![];
        while let Ok(p) = told.recv_timeout(Duration::from_millis(400)) { all.push(p); }
        assert_eq!(all.len(), 10, "{all:?}");
        assert!(all.iter().all(|p| p.1 == all[0].1), "one thread");
        // Both move with the same turns of the screen: five moments, not ten.
        let mut turns: Vec<f64> = all.iter().map(|p| p.2).collect();
        turns.dedup();
        assert_eq!(turns.len(), 5, "{all:?}");
        s.send(0);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(s.hwnd(), 0);
        assert!(told.recv_timeout(Duration::from_millis(50)).is_err_and(|e| e == mpsc::RecvTimeoutError::Disconnected), "all faces are gone");
    }

    #[test]
    fn dirty_places_are_joined() {
        let mut d = Dirty::default();
        d.add(R::new(0., 0., 10., 10.), 1.5, 1000, 1000);
        d.add(R::new(500., 500., 10., 10.), 1.5, 1000, 1000);
        assert_eq!(d.0.len(), 2);
        d.add(R::new(9., 9., 10., 10.), 1.5, 1000, 1000);
        assert_eq!(d.0.len(), 2);
        assert_eq!(d.0[1], RECT { left: 0, top: 0, right: 30, bottom: 30 });
        d.add(R::new(2000., 0., 10., 10.), 1.5, 1000, 1000);
        assert_eq!(d.0.len(), 2, "outside of the window");
        for i in 0..6 { d.add(R::new(i as f32 * 90., 200., 5., 5.), 1.5, 1000, 1000); }
        assert!(d.0.len() <= 4);
    }

    #[test]
    fn a_fault_while_drawing_without_a_window_does_not_break_the_next_picture() {
        assert!(catch_unwind(|| render(10., 10., 1., |c| { c.save(); c.clip(R::new(0., 0., 5., 5.), 2.); panic!("wanted by the test") })).is_err());
        assert_eq!(render(4., 4., 1., |c| c.fill(R::new(0., 0., 4., 4.), 0., Colour::hex(0x102030))).pixel(1, 1), [0x10, 0x20, 0x30, 255]);
    }
}
