//! Hears of new Explorer windows, so that our Finder can take their place, and decides which of them it takes.
//! Until that is known the new window wears a veil: it is there, but nobody sees it. The veil is written on the window itself, so
//! `restore` can lift it in another process, and it goes by itself after a moment whatever Explorer and we do.
use crate::{pump, sys, windows_list};
use std::cell::RefCell;
use std::collections::HashSet;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering::SeqCst};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HANDLE, HWND};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWM_CLOAKED_APP};
use windows::Win32::Graphics::Gdi::{RedrawWindow, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetPropW, GetWindow, GetWindowLongPtrW, IsWindowVisible, RemovePropW, SetLayeredWindowAttributes, SetPropW, SetWindowLongPtrW, CHILDID_SELF,
    EVENT_OBJECT_CREATE, EVENT_OBJECT_DESTROY, EVENT_OBJECT_SHOW, EVENT_OBJECT_UNCLOAKED, GA_ROOT, GWL_EXSTYLE, GW_OWNER, LWA_ALPHA, OBJID_WINDOW,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WS_EX_LAYERED,
};

const EXPLORER: &str = "CabinetWClass";
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(PoisonError::into_inner) }

// ---------------------------------------------------------------- which ones, without Windows

/// What an Explorer window shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    /// The path, or the name Windows has for a place without one, like `::{20D04FE0-3AEA-1069-A2D8-08002B30309D}`.
    pub shows: String,
    /// An ordinary folder on a disk or share, and it is there.
    pub is_dir: bool,
    /// The first chosen item, and whether it is a file.
    pub chosen: Option<String>,
    pub chosen_file: bool,
    /// How many are chosen.
    pub picked: usize,
    /// A name is being typed.
    pub editing: bool,
    /// The list has its items, or the folder has none.
    pub filled: bool,
    pub tabs: usize,
}

/// All that counts for the decision.
#[derive(Debug, Clone, Default)]
pub struct Seen<'a> {
    /// It was open when we started to listen, or we had it already.
    pub before: bool,
    /// The user asked for Explorer and not just for a folder.
    pub by_name: bool,
    pub dialog: bool,
    /// It went from one real folder to another: somebody works with it.
    pub moved: bool,
    /// None while it cannot be read.
    pub view: Option<&'a View>,
    /// Nothing could be read yet, ever: Explorer is slow with its first window after a while.
    pub unread: bool,
    /// Since the window came, or since it could be read for the first time. And since the view is as it is now.
    pub waited: Duration,
    pub same_for: Duration,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Take {
    /// For the Finder: a folder, a file to choose in its folder, or a `mac_into_pc:` place.
    Ours(String),
    Leave,
    Wait,
}

/// This long a window that could be read may take until it is at rest.
const PATIENCE: Duration = Duration::from_millis(1500);
/// This long it may take until it can be read at all. Nobody can work in it before.
const COLD: Duration = Duration::from_millis(5000);
/// Explorer chooses a file only after its list is there.
const SETTLE: Duration = Duration::from_millis(300);
/// A window can begin with Home or This PC and go on to its folder from there.
const SETTLE_PLACE: Duration = Duration::from_millis(600);

/// The places that the Finder has as well.
const PLACES: [(&str, &str); 4] = [
    ("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}", "mac_into_pc:computer"),
    ("::{645FF040-5081-101B-9F08-00AA002F954E}", "mac_into_pc:trash"),
    ("::{F874310E-B6B7-47DC-BC84-B9E6B38F5903}", "mac_into_pc:recents"), // Home
    ("::{679F85CB-0220-4080-B29B-5540CC05AAB6}", "mac_into_pc:recents"), // Quick access, its name before
];

/// Everything that is not clearly a folder of ours stays in Explorer.
pub fn decide(s: &Seen) -> Take {
    // Ours can choose one file and no more.
    let busy = s.view.is_some_and(|v| v.tabs > 1 || v.editing || v.picked > 1);
    if s.before || s.by_name || s.dialog || s.moved || busy || s.waited >= if s.unread { COLD } else { PATIENCE * 2 } { return Take::Leave; }
    if s.unread { return Take::Wait; }
    let late = s.waited >= PATIENCE;
    let Some(v) = s.view else { return if late { Take::Leave } else { Take::Wait } };
    let when = |ready: bool, take: Take| if ready { take } else { Take::Wait };
    if v.is_dir {
        return match &v.chosen {
            Some(file) if v.chosen_file => Take::Ours(file.clone()),
            Some(_) => Take::Ours(v.shows.clone()), // a path to a folder would open that one
            None => when((v.filled || late) && s.same_for >= SETTLE, Take::Ours(v.shows.clone())),
        };
    }
    match PLACES.iter().find(|(id, _)| v.shows.eq_ignore_ascii_case(id)) {
        Some((_, ours)) => when(s.same_for >= SETTLE_PLACE, Take::Ours((*ours).into())),
        None => Take::Leave, // at once: nobody sees it before
    }
}

// ---------------------------------------------------------------- ours first, theirs second

pub struct Look { pub view: Option<View>, pub dialog: bool }

/// One Explorer window and our Finder.
pub trait Desk {
    /// None: the window is gone or does not answer, or nobody wants it taken over any more.
    fn look(&mut self) -> Option<Look>;
    /// Ok only when the folder is open in ours.
    fn open(&mut self, path: &str) -> Result<(), String>;
    fn close(&mut self) -> bool;
    /// It stays, so it has to be seen.
    fn lift(&mut self);
    /// It cannot be read yet, so it may stay unseen a little longer.
    fn hold(&mut self) {}
    /// Since the window came.
    fn now(&self) -> Duration;
    /// A short moment until the next look.
    fn rest(&mut self);
}

#[derive(Debug, Clone, PartialEq)]
pub enum End {
    Taken,
    /// It stays in Explorer and ours was not asked.
    Left,
    /// Ours could not open it, so it stays in Explorer.
    NotOpened(String),
    /// Ours is open, but the window was no longer as before. Both stay.
    Both,
}

/// When it takes longer than this from the wish to the end, the user works in the other one by now.
const LATE: Duration = Duration::from_secs(4);

/// From the first sight of a window to its end. It is closed once at most, and only after ours is open.
pub fn take_over(desk: &mut impl Desk) -> End {
    let end = decide_and_open(desk);
    if end != End::Taken { desk.lift(); }
    end
}

fn decide_and_open(desk: &mut impl Desk) -> End {
    let (mut last, mut since, mut moved, mut read) = (None::<View>, desk.now(), false, None::<Duration>);
    let (path, view) = loop {
        let Some(Look { view, dialog }) = desk.look() else { return End::Left };
        let now = desk.now();
        if view != last {
            since = now;
            if let (Some(a), Some(b)) = (&last, &view) { moved |= a.is_dir && a.shows != b.shows; }
        }
        // Later than that somebody has seen it for a while: then it stays.
        if view.is_some() && now < COLD { read.get_or_insert(now); }
        if read.is_none() && now < HOLD { desk.hold(); }
        let waited = now.saturating_sub(read.unwrap_or_default());
        let seen = Seen { before: false, by_name: false, dialog, moved, view: view.as_ref(), unread: read.is_none(), waited, same_for: now.saturating_sub(since) };
        match (decide(&seen), view) {
            (Take::Ours(path), Some(view)) => break (path, view),
            (Take::Wait, view) => last = view.or(last), // one answer that is missing is no other folder
            _ => return End::Left,
        }
        desk.rest();
    };
    let asked = desk.now();
    if let Err(e) = desk.open(&path) { return End::NotOpened(e); }
    // The list may have got its items meanwhile. Everything else is the work of the user.
    let same = |v: View| View { filled: view.filled, ..v } == view;
    let in_time = |desk: &dyn Fn() -> Duration| desk().saturating_sub(asked) < LATE;
    let still = in_time(&|| desk.now()) && desk.look().is_some_and(|l| !l.dialog && l.view.is_some_and(same));
    // The look may have been slow as well.
    if still && in_time(&|| desk.now()) && desk.close() { End::Taken } else { End::Both }
}

// ---------------------------------------------------------------- the Windows side

pub fn is_explorer(hwnd: i64) -> bool { sys::class_name(sys::hwnd(hwnd)) == EXPLORER }

/// A question or an error belongs to this window and waits for an answer.
pub fn has_dialog(hwnd: i64) -> bool {
    let h = sys::hwnd(hwnd);
    let asks = |w: HWND| unsafe {
        GetWindow(w, GW_OWNER).is_ok_and(|o| o == h) && IsWindowVisible(w).as_bool() && matches!(sys::class_name(w).as_str(), "#32770" | "OperationStatusWindow")
    };
    !unsafe { IsWindowEnabled(h) }.as_bool() || windows_list::top_level().into_iter().any(asks)
}

/// Asks an Explorer window to close, and never any other.
pub fn close(hwnd: i64) -> bool { is_explorer(hwnd) && windows_list::close_window(hwnd) }

fn cloaked(h: HWND) -> u32 {
    let mut cloaked = 0u32;
    let _ = unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size_of::<u32>() as u32) };
    cloaked
}
fn visible(h: HWND) -> bool { unsafe { IsWindowVisible(h) }.as_bool() }

// ---------- Explorer by its name
/// Lets the next window of Explorer through, if it comes soon.
struct Pass(Mutex<Option<Instant>>);
impl Pass {
    fn give(&self, now: Instant) { *lock(&self.0) = Some(now); }
    fn holds(&self, now: Instant) -> bool { lock(&self.0).is_some_and(|given| now.saturating_duration_since(given) < Duration::from_secs(10)) }
    fn used(&self, now: Instant) -> bool { let holds = self.holds(now); *lock(&self.0) = None; holds }
}
static PASS: Pass = Pass(Mutex::new(None));

/// Call this right before starting Explorer for somebody who wants Explorer itself: its next window stays, and is seen at once.
pub fn by_name() { PASS.give(Instant::now()); }

// ---------- the veil
/// Its number: the process that put it on, and which one it was.
const MARK: PCWSTR = w!("MacIntoPcVeil");
/// No window stays unseen for longer than this once it is shown, or once more after a second call of `veil`.
const VEIL: Duration = Duration::from_millis(2000);
/// So long after it came a window that cannot be read is given that time once more.
const HOLD: Duration = Duration::from_millis(2500);

fn mark(h: HWND) -> usize { unsafe { GetPropW(h, MARK) }.0.addr() }
fn ex_style(h: HWND) -> u32 { unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 } }
/// Asks Windows and not the program of the window, so this never waits.
fn alpha(h: HWND, a: u8) -> bool { unsafe { SetLayeredWindowAttributes(h, COLORREF(0), a, LWA_ALPHA) }.is_ok() }
/// May wait for as long as the program of the window hangs: only on a thread that can be spared.
fn layered(h: HWND, on: bool) {
    let with = |ex: u32| if on { ex | WS_EX_LAYERED.0 } else { ex & !WS_EX_LAYERED.0 };
    let write = |ex: u32| unsafe { SetWindowLongPtrW(h, GWL_EXSTYLE, ex as i32 as isize) };
    let (raw, ex) = (sys::raw(h), ex_style(h));
    if with(ex) == ex { return; }
    // While ours waits for the program, that may change its styles too, and ours would write them back. Windows does not tell what
    // was there in between, so somebody looks.
    let (done, last) = (AtomicBool::new(false), AtomicU32::new(ex));
    std::thread::scope(|s| {
        let look = || while !done.load(SeqCst) {
            let now = ex_style(sys::hwnd(raw));
            if now != with(ex) { last.store(now, SeqCst); }
            std::thread::sleep(Duration::from_millis(1));
        };
        let _ = std::thread::Builder::new().name("mac_into_pc veil look".into()).spawn_scoped(s, look);
        write(with(ex));
        done.store(true, SeqCst);
    });
    let last = last.into_inner();
    if last != ex && last != 0 && ex_style(h) != with(last) { write(with(last)); }
}
fn spare(name: &str, work: impl FnOnce() + Send + 'static) -> bool { std::thread::Builder::new().name(name.into()).spawn(work).is_ok() }

/// Takes off the veil with this number and the mark last: until then `restore` finds it. A window that got the handle later has
/// another number or none.
fn uncover(h: HWND, id: usize) {
    if mark(h) != id { return; }
    alpha(h, 255);
    crate::dialogs::unbar_left(h);
    layered(h, false);
    let _ = unsafe { RedrawWindow(Some(h), None, None, RDW_ERASE | RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN) };
    if mark(h) == id { let _ = unsafe { RemovePropW(h, MARK) }; }
}

/// Two threads meet here, the one that puts it on and may hang meanwhile, and whoever lifts it. The one that comes second takes it off.
/// `until`: None for one that stays until it is lifted (dialogs.rs, which has somebody who does that). `clear`: it is on, and the window can be
/// seen all the same: until `dim`, which has to wait for nobody.
/// `fresh`: only for a window that nobody has seen for long.
struct Veil { h: i64, id: usize, until: Mutex<Option<Instant>>, fresh: bool, clear: AtomicBool, bits: AtomicU8 }
const ON: u8 = 1;
const OFF: u8 = 2;
static VEILS: Mutex<Vec<Arc<Veil>>> = Mutex::new(Vec::new());

impl Veil {
    fn wanted(&self) -> bool { self.bits.load(SeqCst) & OFF == 0 }
    fn shade(&self) -> u8 { if self.clear.load(SeqCst) { 255 } else { 0 } }
    fn put(self: &Arc<Self>) {
        let h = sys::hwnd(self.h);
        let mut hidden = false;
        if self.wanted() && mark(h) == self.id {
            layered(h, true);
            // That may have waited for a busy Explorer. A window that somebody has seen meanwhile does not go away again.
            let fresh = !self.fresh || !visible(h) || lock(&self.until).is_none_or(|u| u + Duration::from_millis(300) > Instant::now() + VEIL);
            hidden = self.wanted() && mark(h) == self.id && fresh && alpha(h, self.shade());
        }
        if self.bits.fetch_or(ON, SeqCst) & OFF != 0 { self.end(); } else if !hidden { self.lift(); } else if self.shade() == 0 { alpha(h, 0); } // `dim` came meanwhile
    }
    /// Lifts it when its time is over. False: Windows gives no thread for that.
    fn clock(self: &Arc<Self>) -> bool {
        let me = self.clone();
        spare("mac_into_pc veil timer", move || loop {
            // Under the lock: `keep` takes the end away either before this or not at all.
            let until = lock(&me.until);
            let Some(end) = *until else { return };
            if !me.wanted() || Instant::now() >= end { return me.lift(); }
            drop(until);
            std::thread::sleep(Duration::from_millis(20));
        })
    }
    fn lift(self: &Arc<Self>) {
        let before = self.bits.fetch_or(OFF, SeqCst);
        if before & OFF != 0 { return; }
        // First, and without waiting: it can be seen again even when Explorer hangs.
        if mark(sys::hwnd(self.h)) == self.id { alpha(sys::hwnd(self.h), 255); }
        let me = self.clone();
        if before & ON != 0 { spare("mac_into_pc veil off", move || me.end()); }
    }
    fn end(&self) {
        uncover(sys::hwnd(self.h), self.id);
        lock(&VEILS).retain(|v| v.id != self.id);
    }
}

/// Nobody sees this window until `lift`, or for `VEIL` at most. A second call gives it that time once more. False for one that is
/// see-through already: that is the work of somebody else. Never waits.
pub fn veil(hwnd: i64) -> bool { cover(hwnd, Some(Instant::now() + VEIL), false) }
/// From now on the veil has no end of its own: whoever asks for this has to `lift` it. False: it is off already, or was never on.
pub(crate) fn keep(hwnd: i64) -> bool {
    let Some(v) = lock(&VEILS).iter().find(|v| v.h == hwnd).cloned() else { return false };
    let mut until = lock(&v.until);
    if !v.wanted() { return false; }
    *until = None;
    true
}
/// Makes a window ready to go out of sight later, at once and without its program: until `dim` it is seen as before. Never waits. Whoever
/// asks for this has to `lift` it.
pub(crate) fn prepare(hwnd: i64) -> bool { cover(hwnd, None, true) }
/// Nobody sees a window that was prepared for so long at most, or until `lift`. Never waits: when its program has not answered yet, this comes
/// with that answer.
pub(crate) fn dim_for(hwnd: i64, long: Duration) -> bool {
    let Some(v) = lock(&VEILS).iter().find(|v| v.h == hwnd).cloned() else { return false };
    *lock(&v.until) = Some(Instant::now() + long);
    if !v.clock() { *lock(&v.until) = None; return false; }
    v.clear.store(false, SeqCst);
    if v.bits.load(SeqCst) == ON && mark(sys::hwnd(hwnd)) == v.id { alpha(sys::hwnd(hwnd), 0); }
    v.wanted()
}
/// Nobody sees a window that was prepared any more, until `lift`. Its program may still have to answer from before: a second at most.
pub(crate) fn dim(hwnd: i64) -> bool {
    let Some(v) = lock(&VEILS).iter().find(|v| v.h == hwnd).cloned() else { return false };
    v.clear.store(false, SeqCst);
    let until = Instant::now() + Duration::from_secs(1);
    while v.bits.load(SeqCst) == 0 && Instant::now() < until { std::thread::sleep(Duration::from_millis(1)); }
    let done = v.bits.load(SeqCst) == ON && mark(sys::hwnd(hwnd)) == v.id && alpha(sys::hwnd(hwnd), 0);
    if !done { v.lift(); }
    done
}
fn cover(hwnd: i64, until: Option<Instant>, clear: bool) -> bool {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    let h = sys::hwnd(hwnd);
    let old = lock(&VEILS).iter().find(|v| v.h == hwnd && mark(h) == v.id).cloned();
    if let Some(old) = old { *lock(&old.until) = until; return old.wanted(); }
    if !sys::is_window(h) || ex_style(h) & WS_EX_LAYERED.0 != 0 || mark(h) != 0 { return false; }
    let id = (std::process::id() as usize) << 32 | NEXT.fetch_add(1, SeqCst) as usize;
    let v = Arc::new(Veil { h: hwnd, id, until: Mutex::new(until), fresh: !clear, clear: AtomicBool::new(clear), bits: AtomicU8::new(0) });
    let (timer, worker) = (v.clone(), v.clone());
    // The timer first: no veil without one.
    let timed = until.is_none() || timer.clock();
    if !timed || unsafe { SetPropW(h, MARK, Some(HANDLE(std::ptr::without_provenance_mut(id)))) }.is_err() { v.bits.fetch_or(OFF, SeqCst); return false; }
    lock(&VEILS).push(v.clone());
    if !spare("mac_into_pc veil", move || worker.put()) { v.bits.fetch_or(ON | OFF, SeqCst); v.end(); return false; }
    true
}

/// Unseen for `VEIL` from now on, if it is unseen now. One that can be seen stays so.
pub fn hold(hwnd: i64) {
    if let Some(v) = lock(&VEILS).iter().find(|v| v.h == hwnd && v.bits.load(SeqCst) == ON) { *lock(&v.until) = Some(Instant::now() + VEIL); }
}

/// Shows the window again. Never waits.
pub fn lift(hwnd: i64) {
    let ours: Vec<_> = lock(&VEILS).iter().filter(|v| v.h == hwnd).cloned().collect();
    for v in ours { v.lift(); }
}
fn lift_all() { let all = lock(&VEILS).clone(); for v in all { v.lift(); } }

/// For the parts that draw on windows: this one is not to be seen now.
pub fn is_veiled(hwnd: i64) -> bool { mark(sys::hwnd(hwnd)) != 0 }

/// Lifts every veil that is left, of this process and of one that is gone. Waits a second at most, and all can be seen before.
pub fn restore() {
    lift_all();
    let ours: Vec<usize> = lock(&VEILS).iter().map(|v| v.id).collect();
    let marked = || windows_list::top_level().into_iter().map(|h| (sys::raw(h), mark(h))).filter(|(_, id)| *id != 0).collect::<Vec<_>>();
    let left: Vec<_> = marked().into_iter().filter(|(_, id)| !ours.contains(id)).collect();
    for &(h, _) in &left { alpha(sys::hwnd(h), 255); }
    for (h, id) in left { spare("mac_into_pc veil off", move || uncover(sys::hwnd(h), id)); }
    let until = Instant::now() + Duration::from_secs(1);
    while !marked().is_empty() && Instant::now() < until { std::thread::sleep(Duration::from_millis(10)); }
}

struct State {
    class: &'static str,
    veils: bool,
    /// Windows from before, and those that were told already.
    known: HashSet<i64>,
    told: mpsc::Sender<i64>,
}
impl State {
    fn on(&mut self, event: u32, h: HWND) {
        let raw = sys::raw(h);
        if event == EVENT_OBJECT_DESTROY {
            self.known.remove(&raw); // Windows gives the number to another window later
            return;
        }
        if decide(&Seen { before: self.known.contains(&raw), ..Seen::default() }) == Take::Leave { return; }
        if unsafe { GetAncestor(h, GA_ROOT) } != h || sys::class_name(h) != self.class { return; }
        if event == EVENT_OBJECT_CREATE {
            // Before it is shown at all. The pass is for a window that comes, and Explorer also makes some for later.
            if self.veils && !PASS.holds(Instant::now()) { veil(raw); }
            return;
        }
        // Explorer keeps a window ready that nobody sees. It counts from the moment it is seen.
        if !visible(h) || cloaked(h) != 0 { return; }
        self.known.insert(raw);
        if decide(&Seen { by_name: PASS.used(Instant::now()), ..Seen::default() }) == Take::Leave { lift(raw); return; }
        if self.veils { veil(raw); }
        if self.told.send(raw).is_err() { lift(raw); }
    }
}

thread_local! {
    /// Lives on the thread of the hooks only; Windows delivers the events there.
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

unsafe extern "system" fn on_win_event(_hook: HWINEVENTHOOK, event: u32, h: HWND, object: i32, child: i32, _thread: u32, _time: u32) {
    if object != OBJID_WINDOW.0 || child != CHILDID_SELF as i32 || h.is_invalid() || !matches!(event, EVENT_OBJECT_CREATE | EVENT_OBJECT_DESTROY | EVENT_OBJECT_SHOW | EVENT_OBJECT_UNCLOAKED) { return; }
    if event == EVENT_OBJECT_CREATE { crate::dialogs::heard(h); }
    let _ = STATE.try_with(|s| if let Ok(mut s) = s.try_borrow_mut() { if let Some(s) = s.as_mut() { s.on(event, h); } });
}

/// `restore` lifts every veil of the process, so tests with one take turns, also those of other parts.
#[cfg(test)]
pub(crate) static ONE: Mutex<()> = Mutex::new(());
#[cfg(test)]
static HOOKS: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// So many threads hear of new windows now.
static EARS: AtomicU32 = AtomicU32::new(0);
/// How many threads hear of new windows. When there is one already, dialogs.rs needs none of its own.
pub fn listeners() -> u32 { EARS.load(SeqCst) }
/// Only for dialogs.rs, while no folders are taken over.
pub(crate) fn ears() -> Result<pump::Stop, String> { pump::spawn("mac_into_pc dialog ears", || hook("", false, WINEVENT_SKIPOWNPROCESS, mpsc::channel().0)) }

struct Hooks(Vec<HWINEVENTHOOK>);
impl Drop for Hooks {
    fn drop(&mut self) {
        EARS.fetch_sub(1, SeqCst);
        for &hook in &self.0 {
            let _gone = unsafe { UnhookWinEvent(hook) }.as_bool();
            #[cfg(test)]
            HOOKS.fetch_sub(isize::from(_gone), SeqCst);
        }
        // Also drops the sender, which ends the other thread.
        let _ = STATE.try_with(|s| s.try_borrow_mut().map(|mut s| s.take()));
    }
}

fn hook(class: &'static str, veils: bool, flags: u32, told: mpsc::Sender<i64>) -> Result<Hooks, String> {
    let mut hooks = Hooks(Vec::new());
    EARS.fetch_add(1, SeqCst);
    for (first, last) in [(EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW), (EVENT_OBJECT_UNCLOAKED, EVENT_OBJECT_UNCLOAKED)] {
        let hook = unsafe { SetWinEventHook(first, last, None, Some(on_win_event), 0, 0, WINEVENT_OUTOFCONTEXT | flags) };
        if hook.is_invalid() { return Err("Windows does not tell of new Explorer windows.".into()); }
        hooks.0.push(hook);
        #[cfg(test)]
        HOOKS.fetch_add(1, SeqCst);
    }
    // After the hooks: their first event comes only when this thread waits for messages, so no window is missed in between.
    // One that hid itself was not open for the user yet; one on another desktop was.
    let open = |h: &HWND| sys::class_name(*h) == class && visible(*h) && cloaked(*h) != DWM_CLOAKED_APP;
    let known = windows_list::top_level().into_iter().filter(open).map(sys::raw).collect();
    STATE.with(|s| *s.borrow_mut() = Some(State { class, veils, known, told }));
    Ok(hooks)
}

/// Drop to stop listening.
pub struct Folders { stopped: Arc<AtomicBool>, stop: pump::Stop }
impl Drop for Folders {
    fn drop(&mut self) {
        self.stopped.store(true, SeqCst);
        (self.stop)(); // the last veil is put on before this ends
        let timed: Vec<_> = lock(&VEILS).iter().filter(|v| lock(&v.until).is_some()).cloned().collect(); // the others belong to dialogs.rs
        for v in timed { v.lift(); }
    }
}

/// `opened` gets every Explorer window that appears from now on, once, on a thread of its own, as soon as it is shown. It wears a
/// veil: `take_over` lifts it, or time does.
pub fn start(opened: impl Fn(i64) + Send + Sync + 'static) -> Result<Folders, String> { listen(EXPLORER, true, WINEVENT_SKIPOWNPROCESS, opened) }
/// The same without a veil: changes nothing on any window.
pub fn only_watch(opened: impl Fn(i64) + Send + Sync + 'static) -> Result<Folders, String> { listen(EXPLORER, false, WINEVENT_SKIPOWNPROCESS, opened) }

fn listen(class: &'static str, veils: bool, flags: u32, opened: impl Fn(i64) + Send + 'static) -> Result<Folders, String> {
    let (told, inbox) = mpsc::channel();
    let stopped = Arc::new(AtomicBool::new(false));
    let silent = stopped.clone();
    // Ends when the thread of the hooks drops its sender. Not waited for: `opened` may be the one that stops us.
    std::thread::Builder::new()
        .name("mac_into_pc folders".into())
        .spawn(move || for h in inbox { if !silent.load(SeqCst) { let _ = catch_unwind(AssertUnwindSafe(|| opened(h))); } })
        .map_err(|_| "Windows does not tell of new Explorer windows.")?;
    let stop = pump::spawn("mac_into_pc folder events", move || hook(class, veils, flags, told))?;
    Ok(Folders { stopped, stop })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetLayeredWindowAttributes, PeekMessageW, RegisterClassW, ShowWindow, MSG, PM_REMOVE,
        SW_HIDE, SW_SHOWNOACTIVATE, WM_STYLECHANGED, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
    };

    fn ms(n: u64) -> Duration { Duration::from_millis(n) }
    fn dir(path: &str) -> View { View { shows: path.into(), is_dir: true, filled: true, tabs: 1, ..View::default() } }
    fn place(name: &str) -> View { View { shows: name.into(), tabs: 1, ..View::default() } }
    fn with_file(path: &str) -> View { View { chosen: Some(path.into()), chosen_file: true, picked: 1, ..dir("D:\\Plans") } }
    /// Long enough unchanged, and still in time.
    fn settled(view: &View) -> Take { decide(&Seen { view: Some(view), waited: ms(900), same_for: ms(800), ..Seen::default() }) }
    fn ours(path: &str) -> Take { Take::Ours(path.into()) }

    #[test]
    fn folders_and_chosen_files_come_to_us() {
        assert_eq!(settled(&dir("D:\\Pläne für Köln")), ours("D:\\Pläne für Köln"));
        assert_eq!(settled(&dir("\\\\server\\share\\a b")), ours("\\\\server\\share\\a b"));
        assert_eq!(settled(&with_file("D:\\Plans\\a.dwg")), ours("D:\\Plans\\a.dwg"));
        assert_eq!(settled(&View { chosen_file: false, ..with_file("D:\\Plans\\Old") }), ours("D:\\Plans"), "a chosen folder is not the one that was shown");
        // A file may still be chosen when the list comes; one that is chosen needs no more waiting.
        let early = |v: &View, waited, same_for| decide(&Seen { view: Some(v), waited: ms(waited), same_for: ms(same_for), ..Seen::default() });
        assert_eq!(early(&dir("D:\\Plans"), 100, 0), Take::Wait);
        assert_eq!(early(&with_file("D:\\Plans\\a.dwg"), 100, 0), ours("D:\\Plans\\a.dwg"));
        let empty_list = View { filled: false, ..dir("D:\\Plans") };
        assert_eq!((early(&empty_list, 1000, 900), early(&empty_list, 1600, 1500)), (Take::Wait, ours("D:\\Plans")));
    }

    #[test]
    fn places_of_the_finder_come_to_us_and_all_others_stay() {
        assert_eq!(settled(&place("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}")), ours("mac_into_pc:computer"));
        assert_eq!(settled(&place("::{645ff040-5081-101b-9f08-00aa002f954e}")), ours("mac_into_pc:trash"));
        assert_eq!(settled(&place("::{F874310E-B6B7-47DC-BC84-B9E6B38F5903}")), ours("mac_into_pc:recents"));
        let home = place("::{F874310E-B6B7-47DC-BC84-B9E6B38F5903}");
        assert_eq!(decide(&Seen { view: Some(&home), waited: ms(500), same_for: ms(400), ..Seen::default() }), Take::Wait, "its folder may follow");
        for other in [
            "::{26EE0668-A00A-44D7-9371-BEB064C98683}", // Control Panel
            "::{26EE0668-A00A-44D7-9371-BEB064C98683}\\0",
            "C:\\Users\\Sam\\Desktop\\Plans.zip", "C:\\Users\\Sam\\Desktop\\Plans.zip\\Old",
            "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\\\\\?\\usb#vid_04e8&pid_6860#1", // a phone
            "::{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}", "\\\\server", // the network
            "::{031E4825-7B94-4DC3-B131-E946B44C8DD5}\\Documents.library-ms",
            "search-ms:displayname=a", "D:\\vanished", "",
        ] {
            assert_eq!(settled(&place(other)), Take::Leave, "{other}");
        }
    }

    #[test]
    fn windows_that_belong_to_the_user_stay() {
        let plans = dir("D:\\Plans");
        let good = Seen { view: Some(&plans), waited: ms(900), same_for: ms(800), ..Seen::default() };
        assert_eq!(decide(&good), ours("D:\\Plans"));
        let two = View { tabs: 2, ..with_file("D:\\Plans\\a.dwg") };
        let (typing, many) = (View { editing: true, ..with_file("D:\\Plans\\a.dwg") }, View { picked: 3, ..with_file("D:\\Plans\\a.dwg") });
        for (why, seen) in [
            ("before", Seen { before: true, ..good.clone() }), ("by name", Seen { by_name: true, ..good.clone() }), ("dialog", Seen { dialog: true, ..good.clone() }),
            ("moved", Seen { moved: true, ..good.clone() }), ("a name is typed", Seen { view: Some(&typing), ..good.clone() }), ("many chosen", Seen { view: Some(&many), ..good.clone() }), ("two tabs", Seen { view: Some(&two), ..good.clone() }), ("never at rest", Seen { waited: ms(3000), same_for: ms(0), ..good }),
        ] {
            assert_eq!(decide(&seen), Take::Leave, "{why}");
        }
        let unreadable = |waited| decide(&Seen { waited: ms(waited), ..Seen::default() });
        assert_eq!((unreadable(0), unreadable(1499), unreadable(1500)), (Take::Wait, Take::Wait, Take::Leave), "it could be read before");
        let never = |waited| decide(&Seen { waited: ms(waited), unread: true, ..Seen::default() });
        assert_eq!((never(0), never(4999), never(5000)), (Take::Wait, Take::Wait, Take::Leave));
    }

    /// Stand-in with a clock of its own. `shows` is what the window shows at a time.
    /// `slow` is how long a look takes once ours was asked.
    struct Trial<F> { clock: u64, shows: F, slow: u64, answer: Result<u64, String>, did: Arc<Mutex<Vec<String>>>, held: u64 }
    impl<F: Fn(u64) -> Option<Look>> Desk for Trial<F> {
        fn look(&mut self) -> Option<Look> {
            if !self.did.lock().unwrap().is_empty() { self.clock += self.slow; }
            (self.shows)(self.clock)
        }
        fn lift(&mut self) { self.did.lock().unwrap().push("lift".into()); }
        fn hold(&mut self) { self.held = self.clock; }
        fn open(&mut self, path: &str) -> Result<(), String> {
            self.did.lock().unwrap().push(format!("asked {path}"));
            if self.answer == Ok(u64::MAX) { loop { std::thread::park(); } }
            self.clock += self.answer.clone()?;
            self.did.lock().unwrap().push("open".into());
            Ok(())
        }
        fn close(&mut self) -> bool { self.did.lock().unwrap().push("close".into()); true }
        fn now(&self) -> Duration { ms(self.clock) }
        fn rest(&mut self) { self.clock += 60; }
    }
    fn run(answer: Result<u64, String>, shows: impl Fn(u64) -> Option<Look>) -> (End, String) { run_slow(answer, 0, shows) }
    fn run_slow(answer: Result<u64, String>, slow: u64, shows: impl Fn(u64) -> Option<Look>) -> (End, String) {
        let did = Arc::new(Mutex::new(Vec::new()));
        let end = take_over(&mut Trial { clock: 0, shows, slow, answer, did: did.clone(), held: 0 });
        let did = did.lock().unwrap().join(", ");
        (end, did)
    }
    fn look(view: View) -> Option<Look> { Some(Look { view: Some(view), dialog: false }) }

    #[test]
    fn ours_opens_first_and_theirs_closes_second() {
        let late_view = |t| if t < 400 { Some(Look { view: None, dialog: false }) } else { look(dir("D:\\Plans")) };
        assert_eq!(run(Ok(700), late_view), (End::Taken, "asked D:\\Plans, open, close".into()));
        assert_eq!(run(Err("This item is not there any more.".into()), late_view), (End::NotOpened("This item is not there any more.".into()), "asked D:\\Plans, lift".into()));
        assert_eq!(run(Ok(9000), late_view), (End::Both, "asked D:\\Plans, open, lift".into()), "too late: the user works in the other one");
        // A file that is chosen after the list came.
        let chosen_later = |t| look(if t < 200 { dir("D:\\Plans") } else { with_file("D:\\Plans\\a.dwg") });
        assert_eq!(run(Ok(300), chosen_later), (End::Taken, "asked D:\\Plans\\a.dwg, open, close".into()));
        // One that begins at Home.
        let by_home = |t| look(if t < 300 { place(PLACES[2].0) } else { dir("D:\\Plans") });
        assert_eq!(run(Ok(300), by_home), (End::Taken, "asked D:\\Plans, open, close".into()));
    }

    #[test]
    fn the_first_window_after_a_while_may_be_slow() {
        // Seen on a real PC: nothing can be read of it for some seconds, and then it is a folder as any other.
        let cold = |from: u64| move |t| if t < from { Some(Look { view: None, dialog: false }) } else { look(View { filled: t > from + 900, ..dir("D:\\Plans") }) };
        for from in [1600, 2900, 4500] { assert_eq!(run(Ok(400), cold(from)), (End::Taken, "asked D:\\Plans, open, close".into()), "{from}"); }
        assert_eq!(run(Ok(400), cold(6000)), (End::Left, "lift".into()));
        // The look that begins before the end and is answered after it: by then the window has been there to see for a while.
        struct Blocked(Trial<fn(u64) -> Option<Look>>);
        impl Desk for Blocked {
            fn look(&mut self) -> Option<Look> { self.0.clock += 1500; self.0.look() }
            fn lift(&mut self) { self.0.lift(); }
            fn hold(&mut self) { self.0.hold(); }
            fn open(&mut self, path: &str) -> Result<(), String> { self.0.open(path) }
            fn close(&mut self) -> bool { self.0.close() }
            fn now(&self) -> Duration { self.0.now() }
            fn rest(&mut self) { self.0.rest(); }
        }
        let shows: fn(u64) -> Option<Look> = |t| if t < 5000 { Some(Look { view: None, dialog: false }) } else { look(dir("D:\\Plans")) };
        let mut desk = Blocked(Trial { clock: 0, shows, slow: 0, answer: Ok(400), did: Arc::default(), held: 0 });
        assert_eq!((take_over(&mut desk), desk.0.held), (End::Left, 1500), "held once, before the veil would have ended");
        assert!(ms(1500) < VEIL && ms(3000) > super::HOLD);
        // It stays unseen a little longer, but not until the end.
        for (from, held) in [(300, 240), (2900, 2460), (4500, 2460)] {
            let mut desk = Trial { clock: 0, shows: cold(from), slow: 0, answer: Ok(400), did: Arc::default(), held: 0 };
            assert_eq!((take_over(&mut desk), desk.held), (End::Taken, held));
        }
    }

    #[test]
    fn nothing_closes_while_ours_never_answers() {
        let did = Arc::new(Mutex::new(Vec::new()));
        let seen = did.clone();
        let stuck = std::thread::spawn(move || take_over(&mut Trial { clock: 0, shows: |_| look(dir("D:\\Plans")), slow: 0, answer: Ok(u64::MAX), did: seen, held: 0 }));
        let until = Instant::now() + ms(2000);
        while did.lock().unwrap().is_empty() && Instant::now() < until { std::thread::sleep(ms(5)); }
        std::thread::sleep(ms(200));
        assert_eq!(*did.lock().unwrap(), ["asked D:\\Plans"]);
        assert!(!stuck.is_finished());
    }

    #[test]
    fn a_window_that_changes_meanwhile_stays() {
        // Ours is asked after 300 ms and takes 500: what comes then is the work of the user.
        let changed = |now: View| move |t| look(if t < 500 { dir("D:\\Plans") } else { now.clone() });
        for now in [dir("D:\\Other"), with_file("D:\\Plans\\a.dwg"), View { tabs: 2, ..dir("D:\\Plans") }] {
            assert_eq!(run(Ok(500), changed(now)), (End::Both, "asked D:\\Plans, open, lift".into()));
        }
        // A file was chosen from the start: now its name is typed, or more are chosen.
        let file = with_file("D:\\Plans\\a.dwg");
        for now in [View { editing: true, ..file.clone() }, View { picked: 2, ..file.clone() }, View { tabs: 2, ..file.clone() }] {
            assert_eq!(run(Ok(500), |t| look(if t < 500 { file.clone() } else { now.clone() })), (End::Both, "asked D:\\Plans\\a.dwg, open, lift".into()), "{now:?}");
        }
        let filled_later = |t| look(View { filled: t >= 1700, ..dir("D:\\Plans") });
        assert_eq!(run(Ok(500), filled_later).0, End::Taken, "the list is no work of the user");
        let dialog = |t| Some(Look { view: Some(dir("D:\\Plans")), dialog: t >= 500 });
        assert_eq!(run(Ok(500), dialog).0, End::Both);
        assert_eq!(run(Ok(500), |t| if t < 500 { look(dir("D:\\Plans")) } else { None }).0, End::Both, "closed by hand: not a second time");
        // Before ours was asked.
        let left = (End::Left, "lift".to_string());
        assert_eq!(run(Ok(0), |t| look(dir(if t < 200 { "D:\\Plans" } else { "D:\\Other" }))), left);
        assert_eq!(run(Ok(0), |t| if t < 200 { look(dir("D:\\Plans")) } else { None }), left);
        assert_eq!(run(Ok(0), |_| Some(Look { view: None, dialog: false })), left);
        assert_eq!(run(Ok(0), |_| Some(Look { view: Some(dir("D:\\Plans")), dialog: true })), left);
    }

    #[test]
    fn the_limit_counts_up_to_the_close() {
        let plans = |_| look(dir("D:\\Plans"));
        assert_eq!(run_slow(Ok(3000), 900, plans), (End::Taken, "asked D:\\Plans, open, close".into()));
        assert_eq!(run_slow(Ok(3999), 1900, plans), (End::Both, "asked D:\\Plans, open, lift".into()));
    }

    #[test]
    fn a_pass_is_for_one_window_and_not_for_long() {
        let (pass, now) = (Pass(Mutex::new(None)), Instant::now());
        assert!(!pass.used(now));
        pass.give(now);
        assert_eq!((pass.holds(now), pass.used(now + ms(2000)), pass.used(now + ms(2000))), (true, true, false));
        pass.give(now);
        assert!(!pass.used(now + ms(11_000)));
    }

    // ---------- with windows of our own: one pixel, off every screen, without a button or the focus
    /// Holds a window right after its style was changed, the worst place to hang.
    static HOLD: AtomicBool = AtomicBool::new(false);
    unsafe extern "system" fn plain(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        while msg == WM_STYLECHANGED && HOLD.load(SeqCst) { std::thread::sleep(ms(5)); }
        unsafe { DefWindowProcW(h, msg, wp, lp) }
    }
    fn pump() {
        let mut m = MSG::default();
        while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() { unsafe { DispatchMessageW(&m) }; }
    }
    struct Win(HWND);
    impl Win {
        fn new(class: PCWSTR) -> Win {
            let style = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            unsafe {
                RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain), lpszClassName: class, ..Default::default() }); // the second time it is there already
                Win(CreateWindowExW(style, class, None, WS_POPUP, -31000, -31000, 1, 1, None, None, None, None).expect("a window"))
            }
        }
        fn show(&self) { let _ = unsafe { ShowWindow(self.0, SW_SHOWNOACTIVATE) }; }
        fn hide(&self) { let _ = unsafe { ShowWindow(self.0, SW_HIDE) }; }
        fn cloak(&self, on: bool) { let on = i32::from(on); unsafe { DwmSetWindowAttribute(self.0, DWMWA_CLOAK, (&raw const on).cast(), 4) }.expect("our own window can be cloaked"); }
    }
    impl Drop for Win { fn drop(&mut self) { let _ = unsafe { DestroyWindow(self.0) }; } }
    fn within(limit: u64, done: impl Fn() -> bool) -> bool {
        let until = Instant::now() + ms(limit);
        while !done() { if Instant::now() > until { return false; } pump(); std::thread::sleep(ms(5)); }
        true
    }

    #[test]
    fn new_windows_are_told_once_and_old_ones_never() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        const CLASS: PCWSTR = w!("MacIntoPcFoldersTest");
        let (old, ready) = (Win::new(CLASS), Win::new(CLASS));
        old.show();
        ready.cloak(true);
        ready.show(); // kept ready by its program, nobody saw it yet
        let told = Arc::new(Mutex::new(Vec::new()));
        let list = told.clone();
        let folders = listen("MacIntoPcFoldersTest", false, 0, move |h| list.lock().unwrap().push(h)).expect("it listens");
        let (new, other, unseen) = (Win::new(CLASS), Win::new(w!("MacIntoPcFoldersOther")), Win::new(CLASS));
        other.show();
        old.hide();
        old.show();
        new.show();
        assert!(within(3000, || told.lock().unwrap().contains(&sys::raw(new.0))));
        new.hide();
        new.show();
        ready.cloak(false);
        assert!(within(3000, || told.lock().unwrap().len() >= 2));
        std::thread::sleep(ms(200));
        assert_eq!(*told.lock().unwrap(), [sys::raw(new.0), sys::raw(ready.0)]);
        drop(folders);
        unseen.show();
        std::thread::sleep(ms(200));
        assert_eq!(told.lock().unwrap().len(), 2);
    }

    /// None: seen as always. Some(alpha): see-through; 0 is the veil.
    fn seen(h: HWND) -> Option<u8> {
        let mut a = 0;
        if ex_style(h) & WS_EX_LAYERED.0 == 0 { return None; }
        let _ = unsafe { GetLayeredWindowAttributes(h, None, Some(&mut a), None) };
        Some(a)
    }
    fn free(h: HWND) -> bool { seen(h).is_none() && mark(h) == 0 && !lock(&VEILS).iter().any(|v| v.h == sys::raw(h)) }
    const VEILED: PCWSTR = w!("MacIntoPcVeilTest");

    #[test]
    fn a_veil_goes_when_it_is_lifted_and_by_itself() {
        let _one = lock(&ONE);
        let win = Win::new(VEILED);
        let (h, raw) = (win.0, sys::raw(win.0));
        win.show();
        let style = ex_style(h);
        assert!(veil(raw) && is_veiled(raw));
        assert!(within(1000, || seen(h) == Some(0)));
        lift(raw);
        assert!(within(1000, || free(h)) && ex_style(h) == style);
        // Nobody lifts it: a panic, or an Explorer that never answers.
        let began = Instant::now();
        assert!(veil(raw) && within(1000, || seen(h) == Some(0)));
        assert!(within(4000, || free(h)) && ex_style(h) == style);
        assert!((VEIL - ms(50)..VEIL + ms(500)).contains(&began.elapsed()), "{:?}", began.elapsed());
        // More time for one that is unseen, and none for one that can be seen: that must not go away again.
        let began = Instant::now();
        assert!(veil(raw) && within(1000, || seen(h) == Some(0)));
        std::thread::sleep(ms(1500));
        hold(raw);
        assert!(within(5000, || free(h)) && began.elapsed() >= VEIL + ms(1400), "{:?}", began.elapsed());
        hold(raw);
        assert!(!within(200, || !free(h)), "it stays as it is");
        // Lifted before it is on.
        for _ in 0..50 { veil(raw); lift(raw); assert!(within(1000, || free(h)) && ex_style(h) == style); }
    }

    #[test]
    fn a_prepared_window_is_seen_until_it_goes_and_stays_away_until_it_is_lifted() {
        let _one = lock(&ONE);
        let win = Win::new(VEILED);
        let (h, raw) = (win.0, sys::raw(win.0));
        let style = ex_style(h);
        // This thread has the window, so it may not wait in `dim` for what it has to answer itself.
        let ready = || prepare(raw) && within(1000, || seen(h) == Some(255) && lock(&VEILS).iter().any(|v| v.h == raw && v.bits.load(SeqCst) == ON));
        assert!(ready());
        win.show();
        assert_eq!(seen(h), Some(255), "as before for the eye");
        assert!(dim(raw) && seen(h) == Some(0), "at once");
        // Nothing takes it off by itself, not even the end of the taking over of folders.
        let folders = listen("MacIntoPcVeilTest", true, 0, |_| {}).expect("it listens");
        drop(folders);
        assert!(!within(2500, || seen(h) != Some(0)));
        lift(raw);
        assert!(within(1000, || free(h)) && ex_style(h) == style);
        // Lifted while it was still seen; and one that was never prepared.
        assert!(ready());
        lift(raw);
        assert!(within(1000, || free(h)) && ex_style(h) == style && !dim(raw));
        // The process is gone: `restore` finds it.
        assert!(ready() && dim(raw));
        let other = std::thread::spawn(restore);
        assert!(within(3000, || other.is_finished() && free(h)));
    }

    #[test]
    fn a_window_that_hangs_can_be_seen_again() {
        /// A failure must not leave the window hanging.
        struct Release;
        impl Drop for Release { fn drop(&mut self) { HOLD.store(false, SeqCst); } }
        let _one = lock(&ONE);
        let _release = Release;
        for in_the_middle in [false, true] {
            let (tell, told) = mpsc::channel();
            let (go, wait) = mpsc::channel::<()>();
            let hung = std::thread::spawn(move || {
                let win = Win::new(VEILED);
                win.show();
                HOLD.store(in_the_middle, SeqCst);
                tell.send(sys::raw(win.0)).unwrap();
                // It answers nothing, or hangs while its style is changed.
                if in_the_middle { while wait.try_recv() == Err(mpsc::TryRecvError::Empty) { pump(); std::thread::sleep(ms(5)); } } else { let _ = wait.recv(); }
                assert!(within(3000, || free(win.0)));
            });
            let raw = told.recv().unwrap();
            let (h, began) = (sys::hwnd(raw), Instant::now());
            assert!(veil(raw) && began.elapsed() < ms(1200), "never waits"); // the window hangs for 2 s; a busy PC may take some of that
            std::thread::sleep(VEIL + ms(300));
            assert_eq!(seen(h), in_the_middle.then_some(255), "to be seen although it still hangs");
            assert!(mark(h) != 0, "and to be found by `restore`");
            let began = Instant::now();
            restore();
            assert!(began.elapsed() < ms(1500));
            HOLD.store(false, SeqCst);
            go.send(()).unwrap();
            hung.join().unwrap();
        }
    }

    #[test]
    fn what_the_program_changes_meanwhile_stays() {
        const ACCEPT: u32 = windows::Win32::UI::WindowsAndMessaging::WS_EX_ACCEPTFILES.0;
        let _one = lock(&ONE);
        for on in [true, false] {
            let win = Win::new(VEILED);
            let h = win.0;
            layered(h, !on);
            let (before, raw) = (ex_style(h), sys::raw(h));
            // This thread is busy, so the change waits for it, and then it changes a style of its own.
            let other = std::thread::spawn(move || layered(sys::hwnd(raw), on));
            std::thread::sleep(ms(60));
            unsafe { SetWindowLongPtrW(h, GWL_EXSTYLE, (before | ACCEPT) as i32 as isize) };
            std::thread::sleep(ms(20));
            assert!(within(3000, || other.is_finished()));
            let after = ex_style(h);
            assert_eq!((after & ACCEPT != 0, after & WS_EX_LAYERED.0 != 0), (true, on), "{before:#x} {after:#x}");
        }
    }

    #[test]
    fn restore_lifts_what_a_dead_process_left() {
        let _one = lock(&ONE);
        let win = Win::new(VEILED);
        let h = win.0;
        win.show();
        let style = ex_style(h);
        // All it had done, or it died before the first change of the style, or before the alpha.
        for done in 0..3 {
            unsafe { SetPropW(h, MARK, Some(HANDLE(std::ptr::without_provenance_mut(4 << 32 | 7)))) }.unwrap();
            if done > 0 { layered(h, true); }
            if done > 1 { assert!(alpha(h, 0)); }
            let other = std::thread::spawn(restore);
            assert!(within(3000, || other.is_finished() && free(h)) && ex_style(h) == style, "{done}");
        }
    }

    #[test]
    fn windows_of_others_are_left_alone() {
        let _one = lock(&ONE);
        let win = Win::new(VEILED);
        let (h, raw) = (win.0, sys::raw(win.0));
        layered(h, true);
        assert!(alpha(h, 90) && !veil(raw) && mark(h) == 0);
        lift(raw);
        assert_eq!(seen(h), Some(90));
        layered(h, false);
        assert!(!veil(0));
        // The handle belongs to another window by now: it carries another number, or none.
        assert!(veil(raw) && within(1000, || seen(h) == Some(0)));
        let _ = unsafe { RemovePropW(h, MARK) };
        assert!(alpha(h, 90));
        lift(raw);
        assert!(within(1000, || lock(&VEILS).is_empty()));
        assert_eq!(seen(h), Some(90));
    }

    #[test]
    fn a_new_window_is_veiled_unless_explorer_is_wanted() {
        let _one = lock(&ONE);
        let told = Arc::new(Mutex::new(Vec::new()));
        let list = told.clone();
        let folders = listen("MacIntoPcVeilTest", true, 0, move |h| list.lock().unwrap().push(h)).expect("it listens");
        let new = Win::new(VEILED);
        assert!(within(1000, || seen(new.0) == Some(0)), "before it is shown");
        new.show();
        assert!(within(1000, || told.lock().unwrap().contains(&sys::raw(new.0))) && seen(new.0) == Some(0));
        PASS.give(Instant::now());
        let named = Win::new(VEILED);
        named.show();
        assert!(within(1000, || !PASS.holds(Instant::now())));
        assert!(!within(200, || seen(named.0).is_some() || mark(named.0) != 0));
        assert!(!told.lock().unwrap().contains(&sys::raw(named.0)));
        drop(folders); // switched off, or the end of Mac_into_pc
        assert!(within(600, || free(new.0)));
    }

    #[test]
    fn nothing_is_left_behind() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        for _ in 0..20 {
            let here = Arc::new(());
            let held = Arc::downgrade(&here);
            let folders = start(move |_| { let _ = &here; }).expect("it listens");
            assert_eq!(HOOKS.load(SeqCst), 2);
            drop(folders); // waits for the thread of the hooks
            assert_eq!(HOOKS.load(SeqCst), 0);
            assert!(within(2000, || held.upgrade().is_none()), "the thread that tells has ended");
        }
    }

    #[test]
    fn a_dialog_is_seen_and_only_explorer_is_closed() {
        let win = Win::new(w!("MacIntoPcFoldersTest"));
        let raw = sys::raw(win.0);
        assert!(!has_dialog(raw) && !is_explorer(raw) && !close(raw) && sys::is_window(win.0));
        let _ = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(win.0, false) };
        assert!(has_dialog(raw), "a dialog holds it");
        assert!(!is_explorer(0) && !close(0));
    }
}
