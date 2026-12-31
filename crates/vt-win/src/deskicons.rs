//! The desktop icons of Windows: hide them, and bring them back whatever happens. And the place for ours: a window right above the
//! wallpaper and under all programs.
//!
//! Only the list in the desktop of Explorer is hidden (SysListView32), with ShowWindow alone: Explorer stores nothing of it. A mark
//! on that window says that it was us. It goes with the window, so a new Explorer starts with its icons and without a mark, and any
//! later process can tell what is to be put back. A hidden list without the mark is what the user, or another program, wanted.
use crate::{lights, pump, sys, Rect};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::OnceLock;
use windows::core::{w, HRESULT, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegGetValueW, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME, RRF_RT_REG_DWORD,
};
use windows::Win32::System::Threading::{
    AttachThreadInput, CreateEventW, OpenProcess, RegisterWaitForSingleObject, SetEvent, UnregisterWaitEx, WaitForMultipleObjects, INFINITE, PROCESS_SYNCHRONIZE, WT_EXECUTEONLYONCE,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

const MARK: PCWSTR = w!("MacIntoPc.IconsHidden");
/// On our own window while `lift` holds it over the programs.
const LIFTED: PCWSTR = w!("MacIntoPc.Lifted");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icons {
    Shown,
    /// By us.
    Hidden,
    /// Not by us: ours have no business there either.
    Off,
    /// There is no desktop of Explorer right now.
    Away,
}

/// `list`: whether it shows and whether it has our mark. `off`: "Show desktop icons" of Windows is switched off.
fn told(list: Option<(bool, bool)>, off: bool) -> Icons {
    match list {
        None => Icons::Away,
        Some((true, _)) => Icons::Shown,
        Some((false, true)) if !off => Icons::Hidden,
        Some((false, _)) => Icons::Off,
    }
}

// ---------------------------------------------------------------- the desktop of Explorer

fn child(parent: Option<HWND>, after: Option<HWND>, class: PCWSTR) -> Option<HWND> {
    unsafe { FindWindowExW(parent, after, class, None) }.ok().filter(|h| !h.is_invalid())
}

/// The window with the icons in it, and what holds them: Progman, or a WorkerW on some builds before 24H2.
fn view() -> Option<(HWND, HWND)> {
    let inside = |top: HWND| child(Some(top), None, w!("SHELLDLL_DefView")).map(|v| (top, v));
    if let Some(found) = child(None, None, w!("Progman")).and_then(inside) {
        return Some(found);
    }
    let mut last = None;
    for _ in 0..200 {
        last = Some(child(None, last, w!("WorkerW"))?);
        if let Some(found) = last.and_then(inside) {
            return Some(found);
        }
    }
    None
}
fn list() -> Option<HWND> {
    child(Some(view()?.1), None, w!("SysListView32"))
}

fn marked(h: HWND) -> bool {
    !unsafe { GetPropW(h, MARK) }.is_invalid()
}
fn state(list: Option<HWND>) -> Icons {
    told(list.map(|h| (unsafe { IsWindowVisible(h) }.as_bool(), marked(h))), user_off())
}

/// "Show desktop icons" in the menu of the desktop. Only read, never written.
#[cfg(not(test))]
fn user_off() -> bool {
    number(HKEY_CURRENT_USER, ADVANCED, "HideIcons") == Some(1)
}
/// The stand-in for Explorer carries it on its own window.
#[cfg(test)]
fn user_off() -> bool {
    child(None, None, w!("Progman")).is_some_and(|p| !unsafe { GetPropW(p, w!("HideIcons")) }.is_invalid())
}

/// How the icons of Windows stand now.
pub fn look() -> Icons {
    state(list())
}

/// For the trial program.
pub fn describe() -> String {
    match view() {
        None => "no desktop".into(),
        Some((top, _)) => format!("{} {:#x}, list {:#x}: {:?}", sys::class_name(top), sys::raw(top), list().map_or(0, sys::raw), look()),
    }
}

/// None of this waits for Explorer: a hung one must not hold us.
fn hide_now(list: Option<HWND>) -> Icons {
    let now = state(list);
    let Some(h) = list else { return now };
    match now {
        // Without the mark nobody could put them back.
        Icons::Shown if unsafe { SetPropW(h, MARK, Some(HANDLE(std::ptr::without_provenance_mut(1)))) }.is_ok() => {
            let _ = unsafe { ShowWindowAsync(h, SW_HIDE) };
            Icons::Hidden
        }
        Icons::Off if marked(h) => {
            let _ = unsafe { RemovePropW(h, MARK) }; // the user has switched them off meanwhile: not ours to show again
            Icons::Off
        }
        _ => now,
    }
}

/// Shows them again when a Mac_into_pc has hidden them, this one or one that is gone; else changes nothing. Called by the helper
/// after a crash and at each start.
pub fn restore() {
    let Some(h) = list().filter(|&h| marked(h)) else { return };
    if !user_off() {
        let _ = unsafe { ShowWindowAsync(h, SW_SHOWNA) };
    }
    // The mark last: whoever is killed in between leaves them for the next one to find.
    let _ = unsafe { RemovePropW(h, MARK) };
}

// ---------------------------------------------------------------- keeping them hidden

/// Drop to show them again.
pub struct Hidden(pump::Stop);
impl Drop for Hidden {
    fn drop(&mut self) {
        (self.0)();
    }
}

/// Only when they show now. Survives a restart of Explorer, which starts with its icons, and hides them again when they come back.
pub fn hide() -> Result<Hidden, String> {
    hide_and_tell(|_| {})
}

/// `tell` hears how they stand: at once, after every change, and when another window holds them (then ours has to be laid anew).
/// From a thread of its own; it must not take long.
pub fn hide_and_tell(tell: impl Fn(Icons) + Send + 'static) -> Result<Hidden, String> {
    pump::spawn("desktop icons", move || Keeper::begin(Rc::new(tell))).map(Hidden)
}

const CLASS: PCWSTR = w!("MacIntoPcDeskIcons");
/// No desktop of Explorer: half a minute of looking twice a second, then every five seconds. Its word comes before its desktop is
/// there, and after a sign-in perhaps before anybody of ours listens.
const AGAIN: (u32, u32) = (500, 60);
const RARELY: u32 = 5000;

type Tell = Rc<dyn Fn(Icons)>;
struct Keeper {
    /// Hidden, and not message-only: those hear no broadcasts.
    hub: HWND,
    hooks: Vec<HWINEVENTHOOK>,
    heard: Option<HWND>,
    life: Option<Life>,
    tries: u32,
    said: Option<(Icons, i64)>,
    tell: Tell,
    created: u32,
}
thread_local! {
    static KEEPER: RefCell<Option<Keeper>> = const { RefCell::new(None) };
}
/// Explorer that is killed says nothing, its windows go without an event. So its process is waited for.
struct Life {
    process: HANDLE,
    wait: HANDLE,
}
impl Life {
    fn of(pid: u32, hub: HWND) -> Option<Life> {
        unsafe {
            let process = OpenProcess(PROCESS_SYNCHRONIZE, false, pid).ok()?;
            let mut wait = HANDLE::default();
            if RegisterWaitForSingleObject(&mut wait, process, Some(on_end), Some(hub.0), INFINITE, WT_EXECUTEONLYONCE).is_err() {
                let _ = CloseHandle(process);
                return None;
            }
            Some(Life { process, wait })
        }
    }
}
impl Drop for Life {
    fn drop(&mut self) {
        // Waits for `on_end` when it runs just now; that one waits for nothing.
        let _ = unsafe { (UnregisterWaitEx(self.wait, Some(INVALID_HANDLE_VALUE)), CloseHandle(self.process)) };
    }
}
const ENDED: u32 = WM_APP;
unsafe extern "system" fn on_end(hub: *mut std::ffi::c_void, _: bool) {
    let _ = unsafe { PostMessageW(Some(HWND(hub)), ENDED, WPARAM(0), LPARAM(0)) };
}

struct End;
impl Drop for End {
    fn drop(&mut self) {
        let Some(mut k) = KEEPER.with(|k| k.borrow_mut().take()) else { return };
        k.deaf();
        let _ = unsafe { DestroyWindow(k.hub) };
        restore();
    }
}

impl Keeper {
    fn begin(tell: Tell) -> Result<End, String> {
        let failed = |_| "Windows did not let Mac_into_pc follow the desktop.".to_string();
        let instance = unsafe { GetModuleHandleW(None) }.map_err(failed)?.into();
        let class = WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: instance, lpszClassName: CLASS, ..Default::default() };
        unsafe { RegisterClassW(&class) }; // fails when it is there already, which is fine
        let hub = unsafe { CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, CLASS, None, WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None) }.map_err(failed)?;
        let created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        KEEPER.with(|k| *k.borrow_mut() = Some(Keeper { hub, hooks: Vec::new(), heard: None, life: None, tries: 0, said: None, tell, created }));
        turn();
        Ok(End)
    }
    fn deaf(&mut self) {
        for h in self.hooks.drain(..) {
            let _ = unsafe { UnhookWinEvent(h) };
        }
        (self.heard, self.life) = (None, None);
    }
    /// Events of the one thread of Explorer that has the desktop: nothing comes while nothing changes there.
    fn hear(&mut self, list: HWND) {
        if self.heard == Some(list) {
            return;
        }
        self.deaf();
        let (pid, tid) = sys::window_ids(list);
        for (from, to) in [(EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE), (EVENT_OBJECT_PARENTCHANGE, EVENT_OBJECT_PARENTCHANGE)] {
            let h = unsafe { SetWinEventHook(from, to, None, Some(on_event), pid, tid, WINEVENT_OUTOFCONTEXT) };
            if !h.is_invalid() {
                self.hooks.push(h);
            }
        }
        (self.heard, self.life) = (Some(list), Life::of(pid, self.hub));
    }
    /// What there is to tell.
    fn turn(&mut self) -> Option<(Tell, Icons)> {
        let list = list();
        match list {
            Some(h) => {
                if self.heard != Some(h) { self.tries = 0; } // a new one gets its own half minute to be shown
                self.hear(h); // first: what changes from here on is heard
            }
            None => self.deaf(),
        }
        let mut now = hide_now(list);
        // A new Explorer makes its list first and shows it a moment later: nobody has switched it off.
        if now == Icons::Off && self.tries < AGAIN.1 && self.said.is_some_and(|s| s.0 == Icons::Away) && !user_off() {
            now = Icons::Away;
        }
        self.tries = if now == Icons::Away { (self.tries + 1).min(AGAIN.1) } else { 0 };
        if now == Icons::Away {
            unsafe { SetTimer(Some(self.hub), 1, if self.tries < AGAIN.1 { AGAIN.0 } else { RARELY }, None) };
        } else {
            let _ = unsafe { KillTimer(Some(self.hub), 1) };
        }
        let said = (now, view().filter(|_| now != Icons::Away).map_or(0, |v| sys::raw(v.0)));
        (self.said.replace(said) != Some(said)).then(|| (self.tell.clone(), now))
    }
}

/// Told outside of the borrow: whoever hears it may come back here.
fn turn() {
    let news = KEEPER.with(|k| k.try_borrow_mut().ok().and_then(|mut k| k.as_mut().and_then(Keeper::turn)));
    if let Some((tell, now)) = news {
        tell(now);
    }
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, _: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW.0 {
        return;
    }
    let ours = KEEPER.with(|k| k.try_borrow().is_ok_and(|k| k.as_ref().is_some_and(|k| k.heard == Some(h))));
    if ours || matches!(sys::class_name(h).as_str(), "SysListView32" | "SHELLDLL_DefView") {
        turn();
    }
}

unsafe extern "system" fn on_message(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let created = KEEPER.with(|k| k.try_borrow().ok().and_then(|k| k.as_ref().map(|k| k.created))).unwrap_or(0);
    match msg {
        WM_TIMER => turn(),
        ENDED => {
            KEEPER.with(|k| {
                if let Some(k) = k.try_borrow_mut().ok().as_mut().and_then(|k| k.as_mut()) {
                    k.deaf();
                }
            });
            turn();
        }
        m if m != 0 && m == created => {
            // A new Explorer: its desktop comes soon, so look often again.
            KEEPER.with(|k| if let Ok(mut k) = k.try_borrow_mut() { if let Some(k) = k.as_mut() { k.tries = 0; } });
            turn()
        }
        _ => return unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
    LRESULT(0)
}

// ---------------------------------------------------------------- what else Windows shows there

/// The icons that are no files, and whether Explorer shows hidden files. Only read, never written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Shows {
    pub computer: bool,
    pub home: bool,
    pub network: bool,
    pub trash: bool,
    pub hidden: bool,
}
const EXPLORER: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer";
const ADVANCED: &str = "Advanced";
const PANEL: &str = "HideDesktopIcons\\NewStartPanel";

fn number(root: HKEY, key: &str, name: &str) -> Option<u32> {
    let (mut v, mut n) = (0u32, size_of::<u32>() as u32);
    let (key, name) = (sys::wide(&format!("{EXPLORER}\\{key}")), sys::wide(name));
    let read = unsafe { RegGetValueW(root, PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr()), RRF_RT_REG_DWORD, None, Some((&raw mut v).cast()), Some(&mut n)) };
    read.is_ok().then_some(v)
}
pub fn shows() -> Shows {
    shows_in(HKEY_CURRENT_USER)
}
/// 1 is hidden. Without a word of the user Windows shows the Recycle Bin and nothing else.
fn shows_in(root: HKEY) -> Shows {
    let icon = |id: &str, unsaid: bool| number(root, PANEL, id).map_or(unsaid, |v| v != 1);
    Shows {
        computer: icon("{20D04FE0-3AEA-1069-A2D8-08002B30309D}", false),
        home: icon("{59031a47-3f72-44a7-89c5-5595fe6b30ee}", false),
        network: icon("{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}", false),
        trash: icon("{645FF040-5081-101B-9F08-00AA002F954E}", true),
        hidden: number(root, ADVANCED, "Hidden") == Some(1),
    }
}

struct Key(HKEY);
impl Key {
    fn open(root: HKEY, key: &str) -> Option<Key> {
        let (path, mut k) = (sys::wide(format!("{EXPLORER}\\{key}").trim_end_matches('\\')), HKEY::default());
        unsafe { RegOpenKeyExW(root, PCWSTR(path.as_ptr()), None, KEY_NOTIFY, &mut k) }.is_ok().then_some(Key(k))
    }
}
impl Drop for Key {
    fn drop(&mut self) {
        let _ = unsafe { RegCloseKey(self.0) };
    }
}
/// Stops when dropped.
pub struct Heard(isize, Option<std::thread::JoinHandle<()>>);
impl Drop for Heard {
    fn drop(&mut self) {
        let stop = HANDLE(self.0 as _);
        let _ = unsafe { SetEvent(stop) };
        if let Some(t) = self.1.take() {
            let _ = t.join();
        }
        let _ = unsafe { CloseHandle(stop) };
    }
}
/// `tell` hears that `shows` may have another answer, from a thread of its own that sleeps until Windows wakes it.
pub fn on_shows(tell: impl Fn() + Send + 'static) -> Result<Heard, String> {
    follow_keys(HKEY_CURRENT_USER, tell)
}
fn follow_keys(root: HKEY, tell: impl Fn() + Send + 'static) -> Result<Heard, String> {
    let failed = |_| "Windows did not let Mac_into_pc follow what the desktop shows.".to_string();
    let event = |stays: bool| unsafe { CreateEventW(None, stays, false, None) }.map(|h| h.0 as isize).map_err(failed);
    let (all, root) = ([event(true)?, event(false)?, event(false)?], root.0 as isize);
    let (armed, ready) = std::sync::mpsc::channel();
    let run = move || {
        let (root, all) = (HKEY(root as _), all.map(|h| HANDLE(h as _)));
        let mut keys: [Option<Key>; 2] = [None, None];
        // A key that does not exist yet is waited for at the one above it. Only a key that has spoken is closed: closing a silent
        // one counts as a word, too, and this would never rest.
        let arm = |keys: &mut [Option<Key>; 2], i: usize| {
            keys[i] = None;
            let ways: &[_] = if i == 0 { &[(ADVANCED, REG_NOTIFY_CHANGE_LAST_SET)] } else {
                &[(PANEL, REG_NOTIFY_CHANGE_LAST_SET), ("HideDesktopIcons", REG_NOTIFY_CHANGE_NAME), ("", REG_NOTIFY_CHANGE_NAME)]
            };
            // Keys may come and go while this looks: then it looks again.
            for _ in 0..50 {
                let Some((n, k)) = ways.iter().enumerate().find_map(|(n, w)| Some((n, Key::open(root, w.0)?))) else { break };
                let heard = unsafe { RegNotifyChangeKeyValue(k.0, false, ways[n].1, Some(all[i + 1]), true) }.is_ok();
                keys[i] = Some(k);
                if heard && (n == 0 || Key::open(root, ways[n - 1].0).is_none()) {
                    break;
                }
            }
        };
        arm(&mut keys, 0);
        arm(&mut keys, 1);
        let _ = armed.send(());
        while let i @ 1..=2 = unsafe { WaitForMultipleObjects(&all, false, INFINITE) }.0 {
            arm(&mut keys, i as usize - 1); // first: what changes from here on is heard
            tell();
        }
        drop(keys);
        let _ = unsafe { (CloseHandle(all[1]), CloseHandle(all[2])) };
    };
    let thread = std::thread::Builder::new().name("desktop shows".into()).spawn(run).map_err(|e| e.to_string())?;
    let _ = ready.recv(); // whoever asks `shows` from now on misses nothing
    Ok(Heard(all[0], Some(thread)))
}

// ---------------------------------------------------------------- the owner of what Windows asks

/// A hidden window in the middle of the primary monitor: the owner of every message, question and sheet of Windows. An owner comes to
/// the front with what it owns, so this must never be the window with our icons. 0 when there is none; that is no owner at all.
pub fn asker() -> i64 {
    static ASKER: OnceLock<Option<(i64, pump::Stop)>> = OnceLock::new();
    let made = ASKER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel();
        let stop = pump::spawn("desktop asks", move || unsafe {
            let failed = |e: windows::core::Error| e.to_string();
            let instance = GetModuleHandleW(None).map_err(failed)?.into();
            let class = WNDCLASSW { lpfnWndProc: Some(asks), hInstance: instance, lpszClassName: w!("MacIntoPcDeskAsks"), ..Default::default() };
            RegisterClassW(&class);
            let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class.lpszClassName, None, WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None).map_err(failed)?;
            let _ = tx.send(sys::raw(h));
            Ok(())
        });
        Some((rx.recv().ok()?, stop.ok()?))
    });
    let Some((raw, _)) = made else { return 0 };
    let _px = sys::PhysicalPixels::enter();
    if let Some(m) = screen() {
        let _ = unsafe { SetWindowPos(sys::hwnd(*raw), None, m.x + m.w / 2, m.y + m.h / 2, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
    }
    *raw
}
unsafe extern "system" fn asks(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

// ---------------------------------------------------------------- the place for ours

/// Once, on the thread of the window and before it is shown: it stays under all programs, also when it is clicked and becomes the
/// active one, has no place in Alt+Tab, and neither Alt+F4 nor "minimise all" takes it away.
pub fn tame(hwnd: i64) -> bool {
    let h = sys::hwnd(hwnd);
    if !sys::is_window(h) || !sys::is_ours(sys::window_ids(h).0) || !unsafe { SetWindowSubclass(h, Some(low), 11, 0) }.as_bool() {
        return false;
    }
    unsafe {
        SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE)); // `low` adds what belongs there
        // As large as the screen, but no game and no film: bars and messages stay.
        let _ = SetPropW(h, w!("NonRudeHWND"), Some(HANDLE(std::ptr::without_provenance_mut(1))));
    }
    true
}

unsafe extern "system" fn low(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    match msg {
        WM_WINDOWPOSCHANGING if lp.0 != 0 => {
            let p = unsafe { &mut *(lp.0 as *mut WINDOWPOS) };
            // Becoming active would bring it in front. When its owner is moved, Windows takes it along and says SWP_NOACTIVATE.
            if !p.flags.contains(SWP_NOZORDER) && !p.flags.contains(SWP_NOACTIVATE) {
                p.flags |= SWP_NOOWNERZORDER; // its owner is the desktop, which would come up with it
                if !lifted(h) {
                    match right_above(h) {
                        Some(after) => p.hwndInsertAfter = after,
                        None => p.flags |= SWP_NOZORDER,
                    }
                }
            }
        }
        WM_STYLECHANGING if wp.0 as i32 == GWL_EXSTYLE.0 && lp.0 != 0 => {
            let s = unsafe { &mut *(lp.0 as *mut STYLESTRUCT) };
            s.styleNew = (s.styleNew | WS_EX_TOOLWINDOW.0) & !(WS_EX_APPWINDOW.0 | WS_EX_TOPMOST.0);
        }
        WM_CLOSE => return LRESULT(0),
        WM_SYSCOMMAND if matches!(wp.0 as u32 & 0xFFF0, SC_CLOSE | SC_MINIMIZE | SC_MAXIMIZE | SC_MOVE | SC_SIZE) => return LRESULT(0),
        _ => {}
    }
    unsafe { DefSubclassProc(h, msg, wp, lp) }
}

/// Behind which window `h` has to go to lie right above the desktop. None: it lies there.
/// Windows keeps the desktop of its shell under everything, so "at the bottom" is right above it. Any other window would be under it
/// then, so there it goes behind the one above it. That does not always work: nobody may go behind a window with more rights.
fn right_above(h: HWND) -> Option<HWND> {
    let Some(top) = owner(h) else { return Some(HWND_BOTTOM) };
    let beside = |way| unsafe { GetWindow(top, way) }.ok().filter(|w| !w.is_invalid());
    match beside(GW_HWNDPREV) {
        Some(before) if before == h => None,
        _ if unsafe { GetShellWindow() } == top && beside(GW_HWNDNEXT).is_none() => Some(HWND_BOTTOM),
        Some(before) => Some(before),
        None => Some(HWND_TOP),
    }
}
fn owner(h: HWND) -> Option<HWND> {
    unsafe { GetWindow(h, GW_OWNER) }.ok().filter(|o| !o.is_invalid())
}
fn screen() -> Option<Rect> {
    let (m, _) = sys::monitor_rects(sys::primary())?;
    Some(Rect { x: m.left, y: m.top, w: m.right - m.left, h: m.bottom - m.top })
}

/// An owner of another thread shares its keyboard and focus with us, and a hung Explorer would hold every window of ours.
/// See `desk::keep_apart`. True when they were joined.
fn part(h: HWND, from: HWND) -> Result<bool, String> {
    let (ours, theirs) = (sys::window_ids(h).1, sys::window_ids(from).1);
    let mut joined = false;
    for _ in 0..16 {
        match unsafe { AttachThreadInput(ours, theirs, false) }.ok() {
            Ok(()) => joined = true,
            Err(e) if e.code() == HRESULT::from_win32(ERROR_INVALID_PARAMETER.0) => return Ok(joined), // nothing left to part
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("they are joined again and again".into())
}

/// Shows a tamed window of ours over the whole primary monitor, right above the desktop of Explorer, without taking the focus.
/// The desktop is its owner: Windows keeps a window above its owner, so ours comes along when Win+D lifts the desktop over the
/// programs. False: there is no desktop, or it hangs, and the window is hidden. Not on the thread of a window.
pub fn lay(hwnd: i64) -> bool {
    let h = sys::hwnd(hwnd);
    if !sys::is_window(h) || !sys::is_ours(sys::window_ids(h).0) {
        return false;
    }
    let _ = unsafe { RemovePropW(h, LIFTED) };
    let _px = sys::PhysicalPixels::enter();
    let done = put(h).is_some() && lies(hwnd);
    if !done {
        // Its thread does that when it can. Whoever looks next must not find it lying there still.
        let _ = unsafe { ShowWindowAsync(h, SW_HIDE) };
        for _ in 0..40 {
            if !unsafe { IsWindowVisible(h) }.as_bool() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    done
}
fn put(h: HWND) -> Option<()> {
    let (top, _) = view()?;
    unsafe {
        if SendMessageTimeoutW(top, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, None).0 == 0 {
            return None;
        }
        if owner(h) != Some(top) {
            SetWindowLongPtrW(h, GWLP_HWNDPARENT, sys::raw(top) as isize);
        }
        part(h, top).ok()?;
        let m = screen()?;
        let goes = |after: Option<HWND>| {
            let order = if after.is_some() { SWP_NOOWNERZORDER } else { SWP_NOZORDER };
            SetWindowPos(h, after, m.x, m.y, m.w, m.h, SWP_NOACTIVATE | SWP_SHOWWINDOW | order).is_ok()
        };
        match right_above(h) {
            Some(first) if first != HWND_TOP && first != HWND_BOTTOM => {
                // Not over one that is always on top: ours would become so too, and lie over all programs.
                let next = |w: &HWND| if lights::topmost(*w) { None } else { GetWindow(*w, GW_HWNDPREV).ok().filter(|w| !w.is_invalid()) };
                let up = std::iter::successors(Some(first), next).take(60);
                lights::first_that_goes(up, None, |w| goes((w != h).then_some(w)), |w| lights::unseen(w) || IsIconic(w).as_bool()).is_some()
            }
            place => goes(place),
        }
        .then_some(())
    }
}

/// Under the programs again, if anything has lifted it. Nothing for a window that does not lie on the desktop now.
pub fn sink(hwnd: i64) {
    if lies(hwnd) {
        lay(hwnd);
    }
}

fn lifted(h: HWND) -> bool {
    !unsafe { GetPropW(h, LIFTED) }.is_invalid()
}
/// Over the windows of all programs and under those that are always on top, as our bars are. There it stays until `sink` or `lay`,
/// also when it is clicked. The desktop, its owner, stays where it is. It does not get the keys by this.
/// False: it did not lie on the desktop, or Windows refused; then it is where it was.
pub fn lift(hwnd: i64) -> bool {
    let h = sys::hwnd(hwnd);
    if !lies(hwnd) || !sys::is_ours(sys::window_ids(h).0) || unsafe { SetPropW(h, LIFTED, Some(HANDLE(std::ptr::without_provenance_mut(1)))) }.is_err() {
        return false;
    }
    let to = |place: HWND| unsafe { SetWindowPos(h, Some(place), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER) }.is_ok();
    // Windows lets nobody but the active program go above its window with HWND_TOP. The way over "always on top" is open to all.
    let up = (to(HWND_TOP) && over_programs(h)) || (to(HWND_TOPMOST) && to(HWND_NOTOPMOST) && over_programs(h));
    if !up {
        lay(hwnd);
    }
    up
}
/// Only what is always on top lies above it, and it is not one of those.
fn over_programs(h: HWND) -> bool {
    let top = |h: HWND| unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 != 0;
    let mut next = Some(h);
    // The order may change while we walk along it: never for ever.
    for _ in 0..2000 {
        next = next.and_then(|h| unsafe { GetWindow(h, GW_HWNDPREV) }.ok()).filter(|h| !h.is_invalid());
        match next {
            None => return !top(h),
            Some(other) if !top(other) && unsafe { IsWindowVisible(other) }.as_bool() => return false,
            Some(_) => {}
        }
    }
    false
}

/// False when Explorer restarted, another window holds the icons now, or the screen has another size: `lay` it again.
pub fn lies(hwnd: i64) -> bool {
    let h = sys::hwnd(hwnd);
    if !sys::is_window(h) || !unsafe { IsWindowVisible(h) }.as_bool() {
        return false;
    }
    let _px = sys::PhysicalPixels::enter();
    let mut r = RECT::default();
    // Windows rounds for a program that does not know about scales: a pixel more or less is no other screen.
    let whole = unsafe { GetWindowRect(h, &mut r) }.is_ok()
        && screen().is_some_and(|m| [r.left - m.x, r.top - m.y, r.right - m.x - m.w, r.bottom - m.y - m.h].iter().all(|d| d.abs() < 3));
    whole && view().is_some_and(|(top, _)| owner(h) == Some(top))
}

#[cfg(test)]
mod tests {
    //! The real desktop is never touched. The tests that need windows run on a desktop of their own (CreateDesktopW), which nobody
    //! sees and where `Progman` is a stand-in made by a process of ours. Each part is a test that does nothing anywhere else.
    use super::*;
    use std::process::{Child, Command};
    use std::time::{Duration, Instant};
    use windows::core::PWSTR;
    use windows::Win32::Foundation::WAIT_OBJECT_0;
    use windows::Win32::System::Registry::{RegCreateKeyW, RegDeleteTreeW, RegLoadAppKeyW, RegSetKeyValueW, KEY_ALL_ACCESS, REG_DWORD};
    use windows::Win32::System::StationsAndDesktops::{CloseDesktop, CreateDesktopW, GetThreadDesktop, GetUserObjectInformationW, UOI_NAME};
    use windows::Win32::System::Threading::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, SetActiveWindow};

    #[test]
    fn a_hidden_list_without_our_mark_is_the_wish_of_the_user() {
        assert_eq!(told(None, false), Icons::Away);
        assert_eq!((told(Some((true, false)), false), told(Some((true, true)), false)), (Icons::Shown, Icons::Shown), "Explorer has shown them again");
        assert_eq!((told(Some((false, true)), false), told(Some((false, false)), false)), (Icons::Hidden, Icons::Off));
        assert_eq!(told(Some((false, true)), true), Icons::Off, "switched off while ours were there");
    }

    #[test]
    fn a_window_of_nobody_or_of_others_is_refused() {
        let desktop = sys::raw(unsafe { GetDesktopWindow() });
        assert!(!lay(0) && !lies(0) && !tame(0) && !lay(desktop) && !tame(desktop) && !lift(0) && !lift(desktop));
    }

    /// In a registry of its own: a file in the temp folder that only this process sees.
    #[test]
    fn what_windows_shows_is_read_and_followed() {
        let dir = std::env::temp_dir().join(format!("vt-shows-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (file, mut root) = (sys::wide(&dir.join("hive").to_string_lossy()), HKEY::default());
        unsafe { RegLoadAppKeyW(PCWSTR(file.as_ptr()), &mut root, KEY_ALL_ACCESS.0, 0, None) }.ok().unwrap();
        let set = |key: &str, name: &str, v: u32| unsafe {
            let (key, name) = (sys::wide(&format!("{EXPLORER}\\{key}")), sys::wide(name));
            let mut k = HKEY::default();
            RegCreateKeyW(root, PCWSTR(key.as_ptr()), &mut k).ok().unwrap();
            RegSetKeyValueW(k, None, PCWSTR(name.as_ptr()), REG_DWORD.0, Some((&raw const v).cast()), 4).ok().unwrap();
            RegCloseKey(k).ok().unwrap();
        };
        assert_eq!(shows_in(root), Shows { trash: true, ..Shows::default() }, "nothing said: only the Recycle Bin");
        set(ADVANCED, "Hidden", 2);
        set(PANEL, "{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}", 1);
        unsafe { RegDeleteTreeW(root, PCWSTR(sys::wide(&format!("{EXPLORER}\\HideDesktopIcons")).as_ptr())) }.ok().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let heard = follow_keys(root, move || _ = tx.send(())).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert!(rx.try_recv().is_err(), "silent while nothing changes");
        let told = |what: &str, right: &dyn Fn(Shows) -> bool| {
            let until = Instant::now() + Duration::from_secs(5);
            while !right(shows_in(root)) || rx.try_recv().is_err() { assert!(Instant::now() < until, "{what}"); std::thread::sleep(Duration::from_millis(5)); }
        };
        // Its key is not there before the user first changes something. Windows makes it in two steps.
        set(PANEL, "{20D04FE0-3AEA-1069-A2D8-08002B30309D}", 0);
        told("This PC", &|s| s.computer && !s.network);
        std::thread::sleep(Duration::from_millis(200));
        while rx.try_recv().is_ok() {}
        set(PANEL, "{645FF040-5081-101B-9F08-00AA002F954E}", 1);
        told("no Recycle Bin", &|s| !s.trash);
        set(PANEL, "{20D04FE0-3AEA-1069-A2D8-08002B30309D}", 1);
        told("no This PC", &|s| !s.computer);
        set(ADVANCED, "Hidden", 1);
        told("hidden files", &|s| s.hidden);
        std::thread::sleep(Duration::from_millis(200));
        while rx.try_recv().is_ok() {}
        std::thread::sleep(Duration::from_millis(300));
        assert!(rx.try_recv().is_err(), "at rest again");
        drop(heard);

        // The key comes and goes: the last word always comes after the last change.
        let known = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (to, raw) = (known.clone(), root.0 as isize);
        let heard = follow_keys(root, move || to.store(shows_in(HKEY(raw as _)).computer, std::sync::atomic::Ordering::SeqCst)).unwrap();
        let whole = sys::wide(&format!("{EXPLORER}\\HideDesktopIcons"));
        for round in 0..150 {
            for there in [false, true] {
                if there { set(PANEL, "{20D04FE0-3AEA-1069-A2D8-08002B30309D}", 0) } else { unsafe { RegDeleteTreeW(root, PCWSTR(whole.as_ptr())) }.ok().unwrap() }
                let until = Instant::now() + Duration::from_secs(3);
                while known.load(std::sync::atomic::Ordering::SeqCst) != there { assert!(Instant::now() < until, "round {round}: nobody said that it is {there}"); std::thread::yield_now(); }
            }
        }
        drop(heard);
        unsafe { RegCloseKey(root) }.ok().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---------- a desktop of its own ----------
    const STAGE: &str = "MacIntoPcTest";
    fn desktop_name() -> String {
        let mut name = [0u16; 128];
        let read = unsafe { GetThreadDesktop(GetCurrentThreadId()).and_then(|d| GetUserObjectInformationW(HANDLE(d.0), UOI_NAME, Some(name.as_mut_ptr().cast()), 256, None)) };
        read.map(|()| sys::from_wide(&name)).unwrap_or_default()
    }
    /// Everything below asks this first: on any other desktop it does nothing.
    fn on_stage() -> bool {
        desktop_name().starts_with(STAGE)
    }
    fn log_of(desktop: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("{desktop}.txt"))
    }
    fn name(part: &str) -> [String; 4] {
        [format!("deskicons::tests::{part}"), "--exact".into(), "--ignored".into(), "--nocapture".into()]
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateJobObjectW(rights: *const std::ffi::c_void, name: PCWSTR) -> HANDLE;
        fn SetInformationJobObject(job: HANDLE, what: i32, info: *const std::ffi::c_void, size: u32) -> i32;
        fn AssignProcessToJobObject(job: HANDLE, process: HANDLE) -> i32;
        fn TerminateJobObject(job: HANDLE, code: u32) -> i32;
    }

    /// Runs one part in a process of its own on a new desktop. Fails with what it said.
    /// The job holds it and all it starts: a part that hangs would leave its stand-in for Explorer behind, suspended for ever.
    /// It ends them too when nobody holds it any more, so also when the tests are stopped from outside.
    fn play(part: &str) {
        let desktop = format!("{STAGE}-{}-{part}", std::process::id());
        let wide = sys::wide(&desktop);
        let exe = std::env::current_exe().unwrap();
        let mut line = sys::wide(&format!("\"{}\" {}", exe.display(), name(part).join(" ")));
        unsafe {
            const ALL: u32 = 0x01FF; // every right on this desktop, none on others
            let d = CreateDesktopW(PCWSTR(wide.as_ptr()), None, None, Default::default(), ALL, None).unwrap();
            let start = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(wide.as_ptr().cast_mut()), ..Default::default() };
            let mut p = PROCESS_INFORMATION::default();
            let job = CreateJobObjectW(std::ptr::null(), PCWSTR::null());
            let mut limits = [0u64; 18]; // JOBOBJECT_EXTENDED_LIMIT_INFORMATION
            limits[2] = 0x2000; // LimitFlags: JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            assert_ne!(SetInformationJobObject(job, 9, limits.as_ptr().cast(), size_of_val(&limits) as u32), 0, "{:?}", windows::core::Error::from_thread());
            CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, false, CREATE_NO_WINDOW, None, None, &start, &mut p).unwrap();
            let held = AssignProcessToJobObject(job, p.hProcess) != 0;
            let ended = WaitForSingleObject(p.hProcess, 60_000) == WAIT_OBJECT_0;
            let mut code = 1;
            let _ = GetExitCodeProcess(p.hProcess, &mut code);
            if !ended {
                let _ = TerminateProcess(p.hProcess, 1);
            }
            TerminateJobObject(job, 1);
            let _ = (CloseHandle(p.hThread), CloseHandle(p.hProcess), CloseHandle(job), CloseDesktop(d));
            let said = std::fs::read_to_string(log_of(&desktop)).unwrap_or_default();
            let _ = std::fs::remove_file(log_of(&desktop));
            println!("{said}");
            assert!(held && ended && code == 0 && said.contains("to the end"), "{part}: in the job {held}, ended {ended}, code {code}\n{said}");
        }
    }
    #[test]
    fn hides_and_brings_back_and_leaves_the_wish_of_the_user_alone() {
        play("part_icons");
    }
    #[test]
    fn ours_lies_above_the_desktop_and_under_the_programs() {
        play("part_order");
    }

    #[test]
    fn lifted_over_the_programs_and_sunk_again() {
        play("part_lift");
    }

    #[test]
    fn a_message_of_windows_does_not_lift_ours() {
        play("part_asks");
    }

    // ---------- what runs there ----------
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetShellWindow(h: HWND) -> i32;
    }
    fn note(text: &str) {
        use std::io::Write;
        let f = std::fs::OpenOptions::new().create(true).append(true).open(log_of(&desktop_name()));
        let _ = writeln!(f.unwrap(), "{text}");
    }
    fn speak() {
        std::panic::set_hook(Box::new(|p| note(&format!("FAILED {p}"))));
    }
    fn soon(what: &str, f: impl Fn() -> bool) {
        let until = Instant::now() + Duration::from_secs(8);
        while !f() {
            assert!(Instant::now() < until, "{what}: {} {:?}", describe(), SAID.lock().unwrap());
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    /// Long enough for anything that should not happen.
    fn calm() {
        std::thread::sleep(Duration::from_millis(400));
    }
    fn shown(h: HWND) -> bool {
        unsafe { IsWindowVisible(h) }.as_bool()
    }
    fn pump_until(ends: impl Fn() -> bool) {
        let mut m = MSG::default();
        while !ends() {
            while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe { DispatchMessageW(&m) };
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    const LIFT: u32 = WM_APP + 1;
    unsafe extern "system" fn plain(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match msg {
            WM_APP => LRESULT(isize::from(tame(sys::raw(h)))),
            // What a click does to a window.
            LIFT => unsafe {
                let _ = SetActiveWindow(h);
                let _ = BringWindowToTop(h);
                LRESULT(isize::from(GetActiveWindow() == h))
            },
            _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
        }
    }
    fn make(class: PCWSTR, parent: Option<HWND>) -> HWND {
        unsafe {
            let instance = GetModuleHandleW(None).unwrap().into();
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain), hInstance: instance, lpszClassName: class, ..Default::default() });
            let style = WS_VISIBLE | if parent.is_some() { WS_CHILD } else { WS_POPUP };
            CreateWindowExW(Default::default(), class, w!("stand-in"), style, 0, 0, 300, 200, parent, None, Some(instance), None).unwrap()
        }
    }
    #[test]
    #[ignore = "a part of another test"]
    fn part_explorer() {
        if !on_stage() {
            return;
        }
        let (top, like) = (make(w!("Progman"), None), std::env::var("VT_LIKE").unwrap_or_default());
        if like == "shell" {
            assert_ne!(unsafe { SetShellWindow(top) }, 0);
        }
        let view = make(w!("SHELLDLL_DefView"), Some(top));
        if like == "slow" {
            // The real one makes its list first and shows it later.
            let _ = unsafe { ShowWindow(view, SW_HIDE) };
            make(w!("SysListView32"), Some(view));
            let shows = Instant::now() + Duration::from_millis(900);
            pump_until(|| Instant::now() > shows);
            let _ = unsafe { ShowWindow(view, SW_SHOW) };
        } else {
            make(w!("SysListView32"), Some(view));
        }
        let end = Instant::now() + Duration::from_secs(50);
        pump_until(|| Instant::now() > end);
    }
    #[test]
    #[ignore = "a part of another test"]
    fn part_crash() {
        if !on_stage() {
            return;
        }
        let _hidden = hide().unwrap();
        soon("hidden by the one that crashes", || look() == Icons::Hidden && !shown(list().unwrap()));
        std::process::abort();
    }
    fn begin(part: &str) -> Child {
        begin_like(part, "")
    }
    fn begin_like(part: &str, like: &str) -> Child {
        Command::new(std::env::current_exe().unwrap()).env("VT_LIKE", like).args(name(part)).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap()
    }
    struct Explorer(Child);
    impl Explorer {
        fn begin() -> Explorer {
            Explorer::like("")
        }
        fn like(like: &str) -> Explorer {
            let e = Explorer(begin_like("part_explorer", like));
            soon("the stand-in", || list().is_some_and(shown));
            e
        }
        fn crash(&mut self) {
            let _ = (self.0.kill(), self.0.wait());
            soon("the stand-in is gone", || view().is_none());
        }
    }
    impl Drop for Explorer {
        fn drop(&mut self) {
            let _ = (self.0.kill(), self.0.wait());
        }
    }
    /// Only to our own window there: a broadcast might reach real programs.
    fn explorer_says_it_is_there() {
        let hub = child(None, None, CLASS).unwrap();
        unsafe { PostMessageW(Some(hub), RegisterWindowMessageW(w!("TaskbarCreated")), WPARAM(0), LPARAM(0)) }.unwrap();
    }
    static SAID: std::sync::Mutex<Vec<Icons>> = std::sync::Mutex::new(Vec::new());
    fn heard() -> (std::sync::Arc<std::sync::Mutex<Vec<Icons>>>, impl Fn(Icons) + Send + 'static) {
        let all = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let to = all.clone();
        SAID.lock().unwrap().clear();
        // The same word twice in a row is no news: while Explorer ends, its list can still be there when its view is already gone.
        (all, move |i| {
            let mut all = to.lock().unwrap();
            if all.last() != Some(&i) { all.push(i); }
            SAID.lock().unwrap().push(i);
        })
    }

    #[test]
    #[ignore = "a part of another test"]
    fn part_icons() {
        if !on_stage() {
            return;
        }
        speak();
        let mut explorer = Explorer::begin();
        let (all, tell) = heard();
        let hidden = hide_and_tell(tell).unwrap();
        let first = list().unwrap();
        soon("hidden", || look() == Icons::Hidden && !shown(first));
        let (top, view_) = view().unwrap();
        assert!(shown(top) && shown(view_), "only the list goes");
        note("hidden, the rest of the desktop shows");

        let _ = unsafe { ShowWindow(first, SW_SHOW) };
        soon("hidden again after Explorer showed them", || !shown(first));
        note("hidden again after Explorer showed them");

        explorer.crash();
        soon("told that it is away", || all.lock().unwrap().last() == Some(&Icons::Away));
        calm();
        let mut explorer = Explorer::begin();
        let second = list().unwrap();
        soon("hidden in the new Explorer without its word", || look() == Icons::Hidden && !shown(second));
        soon("told", || *all.lock().unwrap() == [Icons::Hidden, Icons::Away, Icons::Hidden]);
        note("hidden again after a restart of Explorer; told Hidden, Away, Hidden");
        explorer.crash();
        soon("told again that it is away", || all.lock().unwrap().len() == 4);
        let mut explorer = Explorer::begin();
        explorer_says_it_is_there();
        let second = list().unwrap();
        soon("hidden in the third Explorer", || look() == Icons::Hidden && !shown(second) && all.lock().unwrap().len() == 5);
        note("and after the next one, with its word");
        explorer.crash();
        soon("told a third time that it is away", || all.lock().unwrap().len() == 6);
        let mut explorer = Explorer(begin_like("part_explorer", "slow"));
        soon("hidden in the slow Explorer", || look() == Icons::Hidden && !shown(list().unwrap()));
        let second = list().unwrap();
        soon("told, too", || all.lock().unwrap().len() > 6);
        calm();
        assert_eq!(all.lock().unwrap()[5..], [Icons::Away, Icons::Hidden], "a list that does not show yet is no wish of the user");
        note("and after one that shows its icons late");

        drop(hidden);
        soon("shown at the end", || shown(second) && !marked(second));
        note("shown again at the end");

        // Another process leaves them hidden; this one brings them back.
        assert!(!begin("part_crash").wait().unwrap().success());
        calm();
        assert!(!shown(second) && look() == Icons::Hidden);
        restore();
        soon("shown by another process", || shown(second) && look() == Icons::Shown);
        note("a crashed one left them hidden, another process showed them");

        // The user's own choice.
        let _ = unsafe { ShowWindow(second, SW_HIDE) };
        restore();
        calm();
        assert_eq!((shown(second), look()), (false, Icons::Off));
        let (all, tell) = heard();
        let hidden = hide_and_tell(tell).unwrap();
        calm();
        assert_eq!((all.lock().unwrap().clone(), marked(second)), (vec![Icons::Off], false));
        drop(hidden);
        calm();
        assert!(!shown(second), "stays as the user had it");
        note("switched off by the user: untouched by hide, its end and restore");

        let (all, tell) = heard();
        let hidden = hide_and_tell(tell).unwrap();
        let _ = unsafe { ShowWindow(second, SW_SHOW) };
        soon("switched on by the user, hidden by us", || all.lock().unwrap().last() == Some(&Icons::Hidden) && !shown(second));
        // Switched off while ours were there: nothing to bring back.
        let _ = unsafe { SetPropW(view().unwrap().0, w!("HideIcons"), Some(HANDLE(std::ptr::without_provenance_mut(1)))) };
        drop(hidden);
        calm();
        assert!(!shown(second) && !marked(second));
        note("switched off while ours were there: not brought back");
        explorer.crash();
        restore();
        assert_eq!(look(), Icons::Away);
        note("to the end");
    }

    /// Does `a` lie above `b`?
    fn above(a: HWND, b: HWND) -> bool {
        let mut next = unsafe { GetTopWindow(None) }.ok();
        for _ in 0..500 {
            match next {
                Some(h) if h == a => return true,
                Some(h) if h == b => return false,
                Some(h) => next = unsafe { GetWindow(h, GW_HWNDNEXT) }.ok(),
                None => break,
            }
        }
        panic!("neither is there");
    }
    /// A window on a thread of its own, as in Mac_into_pc.
    fn window(class: PCWSTR) -> HWND {
        let (tx, rx) = std::sync::mpsc::channel();
        let class = class.0 as usize;
        std::thread::spawn(move || {
            tx.send(sys::raw(make(PCWSTR(class as *const u16), None))).unwrap();
            pump_until(|| false);
        });
        sys::hwnd(rx.recv().unwrap())
    }

    #[test]
    #[ignore = "a part of another test"]
    fn part_asks() {
        if !on_stage() {
            return;
        }
        speak();
        let _explorer = Explorer::like("shell");
        let (program, ours) = (window(w!("MacIntoPcTestProgram")), window(w!("MacIntoPcTestOurs")));
        assert_eq!(unsafe { SendMessageW(ours, WM_APP, None, None) }.0, 1, "tamed");
        let top = view().unwrap().0;
        assert_eq!(unsafe { GetShellWindow() }, top, "as in the real one, which stays at the bottom");
        assert!(lay(sys::raw(ours)));
        let under = |what: &str| assert!(above(program, ours) && above(ours, top), "{what}: {:?}", [above(program, ours), above(ours, top), above(program, top)]);
        under("laid");
        // A message of Windows comes to the front with its owner.
        let asked = |owner: i64, seen: &dyn Fn()| {
            let t = std::thread::spawn(move || unsafe { MessageBoxW(Some(sys::hwnd(owner)), w!("Problem"), w!("MacIntoPcTestBox"), MB_OK | MB_SETFOREGROUND) });
            let there = || unsafe { FindWindowW(None, w!("MacIntoPcTestBox")) }.ok().filter(|&h| shown(h));
            soon("the message", || there().is_some());
            calm();
            assert!(above(there().unwrap(), program), "the message is in front");
            seen();
            unsafe { PostMessageW(there(), WM_CLOSE, WPARAM(0), LPARAM(0)) }.unwrap();
            t.join().unwrap();
        };
        assert!(asker() != 0 && asker() != sys::raw(ours) && !shown(sys::hwnd(asker())));
        asked(asker(), &|| under("while Windows asks"));
        under("after it asked");
        note("while a message with the hidden owner is open: ours above program = false");
        // The reason for that owner: a window that belongs to ours takes ours along.
        let (tx, rx) = std::sync::mpsc::channel();
        let owner = sys::raw(ours);
        std::thread::spawn(move || {
            let made = unsafe { CreateWindowExW(Default::default(), w!("MacIntoPcTestOurs"), w!("stand-in"), WS_VISIBLE | WS_POPUP, 0, 0, 300, 200, Some(sys::hwnd(owner)), None, None, None) };
            tx.send(sys::raw(made.unwrap())).unwrap();
            pump_until(|| false);
        });
        let owned = sys::hwnd(rx.recv().unwrap());
        unsafe { SendMessageW(owned, LIFT, None, None) };
        assert!(above(ours, program), "ours came along");
        unsafe { PostMessageW(Some(owned), WM_CLOSE, WPARAM(0), LPARAM(0)) }.unwrap();
        soon("closed", || !sys::is_window(owned));
        sink(owner);
        under("sunk");
        note("with ours as the owner it was lifted, and sank again");

        note("to the end");
    }

    #[test]
    #[ignore = "a part of another test"]
    fn part_lift() {
        if !on_stage() {
            return;
        }
        speak();
        let mut explorer = Explorer::like("shell");
        let (program, second, bar, ours) = (window(w!("MacIntoPcTestProgram")), window(w!("MacIntoPcTestProgram")), window(w!("MacIntoPcTestBar")), window(w!("MacIntoPcTestOurs")));
        unsafe { SetWindowPos(bar, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) }.unwrap();
        assert_eq!(unsafe { SendMessageW(ours, WM_APP, None, None) }.0, 1, "tamed");
        let (top, raw) = (view().unwrap().0, sys::raw(ours));
        assert!(!lift(raw), "it does not lie on the desktop yet");
        assert!(lay(raw));
        let order = || [above(bar, ours), above(ours, program), above(ours, second), above(program, top), above(second, top), above(ours, top)];
        let up = |what: &str| assert_eq!(order(), [true; 6], "{what}: under the bar, over the programs, the desktop still under them");
        let down = |what: &str| assert_eq!(order(), [true, false, false, true, true, true], "{what}: under the programs");
        let front = |h: HWND| unsafe { SendMessageW(h, LIFT, None, None) };
        down("laid");
        for round in 0..50 {
            front(if round % 2 == 0 { program } else { second }); // whoever is active: Windows guards its place
            assert!(lift(raw), "round {round}");
            up("lifted");
            front(ours);
            up("clicked while it is up");
            assert!(lift(raw) && lies(raw), "asked again");
            up("lifted twice");
            sink(raw);
            down("sunk");
            front(ours);
            down("clicked after it sank");
        }
        note("50 rounds: under the bar and over both programs, then under both again");
        // Seen on a real PC: the window right above the desktop was of a program with more rights, and nobody may go behind one of those.
        // So ours does not ask for that place, but for the bottom.
        let between = window(w!("MacIntoPcTestProgram"));
        unsafe { SetWindowPos(between, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) }.unwrap();
        assert!(above(ours, between) && above(between, top));
        assert_eq!(right_above(ours), Some(HWND_BOTTOM));
        assert!(lay(raw) && above(between, ours) && right_above(ours).is_none(), "right above the desktop again");
        assert!(lift(raw));
        // What Windows does with a program that the person brings to the front.
        for to in [HWND_TOPMOST, HWND_NOTOPMOST] {
            unsafe { SetWindowPos(program, Some(to), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) }.unwrap();
        }
        assert!(above(program, ours) && above(ours, second), "a program that comes to the front goes over it");
        sink(raw);
        down("sunk from between the programs");
        assert!(lift(raw));
        explorer.crash();
        calm();
        note(&format!("Explorer crashed while it was up: our window lives: {}", sys::is_window(ours)));
        assert!(!lift(raw) && !lay(raw));
        soon("without a desktop it is hidden, not left over the programs", || !sys::is_window(ours) || !shown(ours));
        let _explorer = Explorer::like("shell");
        if sys::is_window(ours) {
            assert!(lay(raw));
            front(ours);
            assert!(above(program, ours) && above(ours, view().unwrap().0), "on the new desktop it lies under the programs again");
        }
        note("to the end");
    }

    #[test]
    #[ignore = "a part of another test"]
    fn part_order() {
        if !on_stage() {
            return;
        }
        speak();
        let mut explorer = Explorer::begin();
        let (program, ours) = (window(w!("MacIntoPcTestProgram")), window(w!("MacIntoPcTestOurs")));
        assert_eq!(unsafe { SendMessageW(ours, WM_APP, None, None) }.0, 1, "tamed");
        let top = view().unwrap().0;
        assert!(lay(sys::raw(ours)) && lies(sys::raw(ours)));
        let under = |what: &str| assert!(above(program, ours) && above(ours, top), "{what}: {:?}", [above(program, ours), above(ours, top), above(program, top)]);
        under("laid");
        assert_eq!(part(ours, top), Ok(false), "parted from Explorer");
        let ex = unsafe { GetWindowLongPtrW(ours, GWL_EXSTYLE) } as u32;
        assert!(ex & WS_EX_TOOLWINDOW.0 != 0 && ex & WS_EX_TOPMOST.0 == 0, "no place in Alt+Tab");
        note("laid: program, ours, desktop; input parted");

        assert_eq!(unsafe { SendMessageW(ours, LIFT, None, None) }.0, 1, "it is active");
        under("clicked");
        note("clicked: active, and still under the program");

        // HWND_TOP alone stays without effect now and then: Windows lets nobody but the active program go above its window.
        for to in [HWND_TOPMOST, HWND_NOTOPMOST] {
            unsafe { SetWindowPos(top, Some(to), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) }.unwrap();
        }
        assert!(above(top, program) && above(ours, top), "Win+D: {:?}", [above(top, program), above(ours, top)]);
        note("the desktop was lifted over the program: ours came along");
        assert_eq!(unsafe { SendMessageW(ours, LIFT, None, None) }.0, 1);
        assert!(above(top, program) && above(ours, top), "clicked while it is up");
        note("clicked while it is up: stays there");
        unsafe { SetWindowPos(top, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) }.unwrap();
        under("down again, before anybody lays it");
        assert!(lay(sys::raw(ours)));
        under("back");

        let _ = unsafe { SendMessageW(ours, WM_CLOSE, None, None) };
        let _ = unsafe { SendMessageW(ours, WM_SYSCOMMAND, Some(WPARAM(SC_MINIMIZE as usize)), None) };
        assert!(lies(sys::raw(ours)), "Alt+F4 and minimise all");

        explorer.crash();
        calm();
        note(&format!("Explorer crashed: our window lives: {}, lies: {}", sys::is_window(ours), lies(sys::raw(ours))));
        assert!(!lies(sys::raw(ours)));
        let _explorer = Explorer::begin();
        let ours = if sys::is_window(ours) { ours } else { window(w!("MacIntoPcTestOurs")) };
        let top = view().unwrap().0;
        assert!(unsafe { SendMessageW(ours, WM_APP, None, None) }.0 == 1 && lay(sys::raw(ours)));
        assert!(above(ours, top), "laid on the new desktop");
        // The stand-in is born over the program. Once it is at the bottom, ours has to be down there too.
        unsafe { SetWindowPos(top, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) }.unwrap();
        assert!(above(program, ours) && above(ours, top) && lies(sys::raw(ours)), "under the program in the new Explorer");
        note("laid again in the new Explorer");
        note("to the end");
    }
}
