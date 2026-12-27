//! Hiding the Windows taskbar, and always getting it back.
//!
//! The safety net, in order: the state file with the original auto-hide setting, written before anything changes;
//! a mark in shared memory that outlives a deleted file while the app or its watchdog runs; one lock for the one
//! taskbar around every hide and restore, between processes too; and the watchdog process.
//! File and mark are only dropped after the taskbar was SEEN back: a request that Explorer did not answer in time
//! may still arrive later.
//! Only the real taskbar is ever touched: the bars of the process that owns the shell window.
use crate::sys::{self, Handle, PhysicalPixels};
use crate::tray;
use crate::windows_list::exe_of;
use std::fs;
use std::io::{ErrorKind, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Mutex, PoisonError};
use std::thread::{self, sleep};
use std::time::Duration;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS, HWND, INVALID_HANDLE_VALUE, LPARAM, WAIT_ABANDONED,
    WAIT_OBJECT_0,
};
use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH};
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, UnmapViewOfFile, FILE_MAP_ALL_ACCESS, MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE,
};
use windows::Win32::System::Threading::{
    CreateMutexW, OpenProcess, ReleaseMutex, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE,
};
use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, ABS_ALWAYSONTOP, ABS_AUTOHIDE, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetShellWindow, GetWindowRect, IsWindowVisible, ShowWindowAsync, SW_HIDE, SW_SHOWNA,
};

/// Always on top, no auto-hide: what a fresh Windows has.
const PLAIN_VISIBLE: u32 = ABS_ALWAYSONTOP;
const LOCK_WAIT: Duration = Duration::from_secs(5);
/// How often to look again before giving up; with the real taskbar a look is 50 ms, so about 2 seconds.
const LOOKS: usize = 40;

const NOT_FOUND: &str = "The Windows taskbar was not found. Explorer may be restarting.";
const OTHERS: &str = "The Windows taskbar is already hidden by another program, so Mac_into_pc leaves it alone.";
const UNREACHABLE: &str = "Mac_into_pc could not reach the Windows taskbar.";
const NOT_HIDDEN: &str = "The Windows taskbar did not hide.";
const NOT_BACK: &str = "The Windows taskbar did not come back yet. Mac_into_pc will try again.";
const BUSY: &str = "Another Mac_into_pc is changing the taskbar right now.";

// ---------------------------------------------------------------- the state file

#[derive(serde::Deserialize)]
struct Saved {
    abm_state: u32,
}

fn format_state(abm_state: u32) -> String {
    format!("{{\"abm_state\":{abm_state}}}")
}

/// None when the text is not something `format_state` could have written.
fn parse_state(text: &str) -> Option<u32> {
    let saved: Saved = serde_json::from_str(text).ok()?;
    (saved.abm_state & !(ABS_AUTOHIDE | ABS_ALWAYSONTOP) == 0).then_some(saved.abm_state)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Record {
    Missing,
    Damaged,
    State(u32),
}

fn read(file: &Path) -> Record {
    match fs::read_to_string(file) {
        Ok(text) => parse_state(&text).map_or(Record::Damaged, Record::State),
        Err(e) if e.kind() == ErrorKind::NotFound => Record::Missing,
        Err(_) => Record::Damaged,
    }
}

fn wide_path(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

/// Writes the file whole or not at all, and never replaces one that is there. False when one was there already.
fn write_new(file: &Path, state: u32) -> Result<bool, String> {
    let failed = |e: &dyn std::fmt::Display| format!("Mac_into_pc could not write {}: {e}", file.display());
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir).map_err(|e| failed(&e))?;
    }
    let mut temp = file.as_os_str().to_owned();
    temp.push(format!(".{}.tmp", std::process::id()));
    let temp = PathBuf::from(temp);
    let written = fs::File::create(&temp).and_then(|mut f| {
        f.write_all(format_state(state).as_bytes())?;
        f.sync_all()
    });
    if let Err(e) = written {
        let _ = fs::remove_file(&temp);
        return Err(failed(&e));
    }
    // Without MOVEFILE_REPLACE_EXISTING this fails when the file is there.
    let (from, to) = (wide_path(&temp), wide_path(file));
    let result = match unsafe { MoveFileExW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr()), MOVEFILE_WRITE_THROUGH) } {
        Ok(()) => Ok(true),
        Err(e) if [ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS].iter().any(|c| e.code() == c.to_hresult()) => Ok(false),
        Err(e) => Err(failed(&e)),
    };
    if result != Ok(true) {
        let _ = fs::remove_file(&temp);
    }
    result
}

// ---------------------------------------------------------------- lock and mark, shared between processes

/// Name of a kernel object for this state file. FNV-1a: the same in every process and build.
fn object_name(file: &Path, kind: &str) -> String {
    let full = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
    let text = full.to_string_lossy().to_lowercase();
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
    format!("Local\\Mac_into_pc-taskbar-{kind}-{hash:016x}")
}

/// There is one taskbar, so there is one lock, whatever the state file. Tests lock per folder instead, so that they
/// neither wait for each other nor for a Mac_into_pc that is really running.
fn lock_name(file: &Path) -> String {
    let scope = if cfg!(test) { file.parent().unwrap_or(file) } else { Path::new("C:\\") };
    object_name(scope, "lock")
}

/// Between processes too. A holder that died leaves it abandoned, which counts as free.
struct Lock(Handle);
impl Lock {
    fn take(file: &Path, wait: Duration) -> Result<Lock, String> {
        let name = sys::wide(&lock_name(file));
        let mutex = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }
            .map_err(|e| format!("Mac_into_pc could not lock the taskbar state: {e}"))?;
        let mutex = Handle(mutex);
        let ms = u32::try_from(wait.as_millis()).unwrap_or(INFINITE - 1);
        let got = unsafe { WaitForSingleObject(mutex.0, ms) };
        if got == WAIT_OBJECT_0 || got == WAIT_ABANDONED {
            Ok(Lock(mutex))
        } else {
            Err(BUSY.into())
        }
    }
}
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = unsafe { ReleaseMutex(self.0 .0) };
    }
}

/// "Process x hid the taskbar, and this was its auto-hide state", in shared memory named after the state file.
/// It lives while any process holds it (the app after hide(), the watchdog from its start), so it outlasts a
/// deleted state file.
struct Mark {
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    _mapping: Handle,
}
// SAFETY: the view is shared memory that is only used through one atomic.
unsafe impl Send for Mark {}
unsafe impl Sync for Mark {}

const HIDDEN_BY_US: u64 = 0x100;
const STATE_BITS: u64 = (ABS_AUTOHIDE | ABS_ALWAYSONTOP) as u64;

impl Mark {
    fn open(file: &Path) -> Option<Mark> {
        let name = sys::wide(&object_name(file, "mark"));
        let mapping =
            unsafe { CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, 8, PCWSTR(name.as_ptr())) };
        let mapping = Handle(mapping.ok()?);
        // A new mapping is all zeros: not hidden.
        let view = unsafe { MapViewOfFile(mapping.0, FILE_MAP_ALL_ACCESS, 0, 0, 8) };
        (!view.Value.is_null()).then_some(Mark { view, _mapping: mapping })
    }
    fn cell(&self) -> &AtomicU64 {
        // SAFETY: the view is page aligned, at least 8 bytes, and lives as long as self.
        unsafe { &*(self.view.Value as *const AtomicU64) }
    }
    fn get(&self) -> Option<u32> {
        let value = self.cell().load(Ordering::SeqCst);
        (value & HIDDEN_BY_US != 0).then_some((value & STATE_BITS) as u32)
    }
    /// The process that hid it last.
    fn owner(&self) -> Option<u32> {
        let value = self.cell().load(Ordering::SeqCst);
        (value & HIDDEN_BY_US != 0).then_some((value >> 32) as u32)
    }
    fn set(&self, state: u32) {
        let owner = u64::from(std::process::id()) << 32;
        self.cell().store(owner | HIDDEN_BY_US | (u64::from(state) & STATE_BITS), Ordering::SeqCst);
    }
    fn clear(&self) {
        self.cell().store(0, Ordering::SeqCst);
    }
}
impl Drop for Mark {
    fn drop(&mut self) {
        let _ = unsafe { UnmapViewOfFile(self.view) };
    }
}

/// Marks this process keeps for its whole life, so that its watchdog can read them when the file is gone.
static KEPT: Mutex<Vec<(String, Mark)>> = Mutex::new(Vec::new());

fn keep(file: &Path, mark: Mark) {
    let name = object_name(file, "mark");
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if !kept.iter().any(|(n, _)| *n == name) {
        kept.push((name, mark));
    }
}

// ---------------------------------------------------------------- the taskbar, real or pretend

/// The Windows taskbar as hide and restore see it. Tests use a pretend one.
trait Taskbar: Sync {
    /// Windows of the real taskbar, main bar first; empty while Explorer is not running.
    fn bars(&self) -> Vec<i64>;
    fn visible(&self, bar: i64) -> bool;
    /// Asks without waiting, so a frozen Explorer cannot freeze us.
    fn show(&self, bar: i64, visible: bool);
    /// Auto-hide state; None when the real taskbar cannot be asked right now.
    fn state(&self) -> Option<u32>;
    /// False when the request could not be given to the real taskbar.
    fn set_state(&self, state: u32) -> bool;
    /// A short wait between two looks.
    fn pause(&self);
}

struct RealTaskbar;

impl Taskbar for RealTaskbar {
    fn bars(&self) -> Vec<i64> {
        real_bars()
    }
    fn visible(&self, bar: i64) -> bool {
        unsafe { IsWindowVisible(sys::hwnd(bar)) }.as_bool()
    }
    fn show(&self, bar: i64, visible: bool) {
        let _ = unsafe { ShowWindowAsync(sys::hwnd(bar), if visible { SW_SHOWNA } else { SW_HIDE }) };
    }
    fn state(&self) -> Option<u32> {
        appbar_message(ABM_GETSTATE, 0).map(|s| s as u32 & (ABS_AUTOHIDE | ABS_ALWAYSONTOP))
    }
    fn set_state(&self, state: u32) -> bool {
        appbar_message(ABM_SETSTATE, state).is_some()
    }
    fn pause(&self) {
        sleep(Duration::from_millis(50));
    }
}

fn appbar_message(message: u32, state: u32) -> Option<usize> {
    let main = *real_bars().first()?;
    let data = APPBARDATA { hWnd: sys::hwnd(main), lParam: LPARAM(state as isize), ..Default::default() };
    ask_explorer(message, data).map(|(answer, _)| answer)
}

/// SHAppBarMessage talks to the first window of class Shell_TrayWnd, which may belong to another program, and it
/// waits for Explorer. So: only when that window is the real taskbar, or the tray window of another Mac_into_pc, which
/// passes everything on to it, and on a helper thread with a time limit. Past our own tray window it goes directly.
/// None: not sent, or no answer in time; then it may still arrive. Requests arrive in the order they were made.
pub(crate) fn ask_explorer(message: u32, data: APPBARDATA) -> Option<(usize, APPBARDATA)> {
    struct Carried(APPBARDATA);
    // SAFETY: plain numbers; the window handle in it is only a name.
    unsafe impl Send for Carried {}
    let main = *real_bars().first()?;
    // Until the answer is there, our own tray window does not step in front.
    let _asking = tray::ASKING.read().unwrap_or_else(PoisonError::into_inner);
    let first = tray::first_tray();
    let ours = sys::is_ours(sys::window_ids(first).0);
    let lost = tray::lost(first);
    let through_mac_into_pc = || lost.is_some() && tray::explorer_tray().map(sys::raw) == Some(main);
    if sys::raw(first) != main && !through_mac_into_pc() {
        return None;
    }
    let carried = Carried(APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..data });
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("mac_into_pc taskbar".into())
        .spawn(move || {
            let mut carried = carried;
            let _px = PhysicalPixels::enter(); // rectangles in real pixels, on this thread too
            let whole: &mut Carried = &mut carried;
            let answer = if ours {
                tray::ask_directly(sys::hwnd(main), message, &mut whole.0)
            } else {
                Some(unsafe { SHAppBarMessage(message, &mut whole.0) })
            };
            if let Some(answer) = answer {
                let _ = tx.send((answer, carried));
            }
        })
        .ok()?;
    let (answer, carried) = rx.recv_timeout(Duration::from_secs(2)).ok()?;
    tray::answered(first, lost).then_some((answer, carried.0))
}

fn windows_of_class(class: PCWSTR) -> Vec<HWND> {
    let mut found: Vec<HWND> = Vec::new();
    // The cap only guards against the list changing under us.
    while found.len() < 32 {
        match unsafe { FindWindowExW(None, found.last().copied(), class, PCWSTR::null()) } {
            Ok(h) if !found.contains(&h) => found.push(h),
            _ => break,
        }
    }
    found
}

/// A taskbar-class window and who owns it.
struct Found {
    hwnd: i64,
    main: bool,
    pid: u32,
    exe: String,
}

/// The bars of the real taskbar, main bar first: those of the process that owns the shell window, or, with no
/// shell window, of Windows' own explorer.exe. Bars of other programs with the same class names are left out.
fn pick_real(found: &[Found], shell_pid: Option<u32>, explorer: &str) -> Vec<i64> {
    let real = |f: &&Found| match shell_pid {
        Some(pid) => f.pid == pid,
        None => f.exe.eq_ignore_ascii_case(explorer),
    };
    let Some(main) = found.iter().filter(real).find(|f| f.main) else { return Vec::new() };
    std::iter::once(main.hwnd).chain(found.iter().filter(real).filter(|f| !f.main).map(|f| f.hwnd)).collect()
}

fn real_bars() -> Vec<i64> {
    let shell = unsafe { GetShellWindow() };
    let shell_pid = Some(sys::window_ids(shell).0).filter(|&pid| !shell.is_invalid() && pid != 0);
    let mut found = Vec::new();
    for (class, main) in [(w!("Shell_TrayWnd"), true), (w!("Shell_SecondaryTrayWnd"), false)] {
        for h in windows_of_class(class) {
            let pid = sys::window_ids(h).0;
            let exe = if shell_pid.is_none() { exe_of(pid) } else { String::new() };
            found.push(Found { hwnd: sys::raw(h), main, pid, exe });
        }
    }
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    pick_real(&found, shell_pid, &format!("{windows}\\explorer.exe"))
}

// ---------------------------------------------------------------- hide and restore, with the lock held

fn hide_with(tb: &dyn Taskbar, file: &Path, mark: Option<&Mark>) -> Result<(), String> {
    let Some(&main) = tb.bars().first() else { return Err(NOT_FOUND.into()) };
    let original = match read(file) {
        // An earlier run hid it and did not get to put it back: that file holds the original.
        Record::State(state) => state,
        Record::Damaged => {
            restore_with(tb, file, mark)?;
            return hide_with(tb, file, mark);
        }
        Record::Missing => {
            let original = match mark.and_then(Mark::get) {
                // Hidden by us, and the file was deleted since.
                Some(state) => state,
                None if !tb.visible(main) => return Err(OTHERS.into()),
                None => tb.state().ok_or(UNREACHABLE)?,
            };
            if !write_new(file, original)? {
                return hide_with(tb, file, mark);
            }
            original
        }
    };
    if let Some(mark) = mark {
        mark.set(original);
    }
    if !tb.set_state(ABS_AUTOHIDE) {
        // The request may still arrive, and the taskbar may be hidden from before: only restore() may drop the record.
        return Err(UNREACHABLE.into());
    }
    for bar in tb.bars() {
        tb.show(bar, false);
    }
    for _ in 0..LOOKS {
        let bars = tb.bars();
        if !bars.is_empty() && bars.iter().all(|&b| !tb.visible(b)) {
            return Ok(());
        }
        tb.pause();
    }
    Err(NOT_HIDDEN.into())
}

/// Explorer shows its taskbar again by itself, within seconds of being hidden and whenever it wants attention.
/// Only with a whole record: without one it is not (or no longer) ours to hide.
fn keep_with(tb: &dyn Taskbar, file: &Path) {
    if !matches!(read(file), Record::State(_)) {
        return;
    }
    let shown: Vec<i64> = tb.bars().into_iter().filter(|&b| tb.visible(b)).collect();
    if shown.is_empty() {
        return;
    }
    // Without auto-hide the hidden taskbar would still hold its strip of the screen. Not asked again when lost.
    if tb.state().is_some_and(|s| s & ABS_AUTOHIDE == 0) {
        tb.set_state(ABS_AUTOHIDE);
    }
    for bar in shown {
        tb.show(bar, false);
    }
}

/// The file is back to nothing and so is the mark: the taskbar was seen as it should be.
fn forget(file: &Path, mark: Option<&Mark>) -> Result<(), String> {
    match fs::remove_file(file) {
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(format!("Mac_into_pc could not delete {}: {e}", file.display())),
        _ => {}
    }
    if let Some(mark) = mark {
        mark.clear();
    }
    Ok(())
}

/// With no file, the mark alone may still say that we hid it.
fn restore_with(tb: &dyn Taskbar, file: &Path, mark: Option<&Mark>) -> Result<(), String> {
    let record = read(file);
    let marked = mark.and_then(Mark::get);
    if record == Record::Missing && marked.is_none() {
        // Not hidden by us, or already back: change nothing.
        return Ok(());
    }
    // Explorer may be restarting.
    let mut bars = tb.bars();
    for _ in 0..LOOKS {
        if !bars.is_empty() {
            break;
        }
        tb.pause();
        bars = tb.bars();
    }
    if bars.is_empty() {
        return Err(NOT_FOUND.into());
    }
    let hidden = bars.iter().any(|&b| !tb.visible(b));
    if !hidden {
        // Visible without auto-hide is not what we left: somebody put it back since, so the old record is worth nothing.
        let now = tb.state().ok_or(UNREACHABLE)?;
        if now & ABS_AUTOHIDE == 0 {
            return forget(file, mark);
        }
    }
    // A damaged file: the mark knows the original. Without it, leave auto-hide alone when nothing was hidden,
    // and use the plain state when the taskbar is hidden (our auto-hide replaced whatever was there).
    let target = match record {
        Record::State(state) => Some(state),
        _ => marked.or(hidden.then_some(PLAIN_VISIBLE)),
    };
    let state_set = target.is_none_or(|state| tb.set_state(state));
    // Seeing the taskbar matters most: shown even when the auto-hide setting cannot be put back yet.
    for &bar in &bars {
        tb.show(bar, true);
    }
    if !state_set {
        // The file stays, so a later try puts the setting back.
        return Err(UNREACHABLE.into());
    }
    for _ in 0..LOOKS {
        let now = tb.bars();
        let shown = !now.is_empty() && now.iter().all(|&b| tb.visible(b));
        if shown {
            let Some(target) = target else { return forget(file, mark) };
            // No answer costs 2 seconds each time, so it is not asked again here: the caller tries later.
            let now = tb.state().ok_or(NOT_BACK)?;
            if now & ABS_AUTOHIDE == target & ABS_AUTOHIDE {
                return forget(file, mark);
            }
        }
        tb.pause();
    }
    Err(NOT_BACK.into())
}

/// The watchdog's work once the app is gone. It leaves early only when it has put the taskbar back, or when there
/// is nothing of ours to undo and the real taskbar is visible, or when a newer run (`pid` was ours) has hidden it
/// again: that one has a watchdog of its own.
fn after_exit(tb: &dyn Taskbar, file: &Path, mark: Option<&Mark>, pid: u32, tries: usize, gap: Duration) {
    for _ in 0..tries {
        if let Ok(_lock) = Lock::take(file, LOCK_WAIT) {
            if mark.and_then(Mark::owner).is_some_and(|owner| owner != pid) {
                return;
            }
            let ours = file.exists() || mark.and_then(Mark::get).is_some();
            if ours {
                if restore_with(tb, file, mark).is_ok() {
                    return;
                }
            } else if tb.bars().first().is_some_and(|&main| tb.visible(main)) {
                return;
            }
        }
        sleep(gap);
    }
}

fn hide_in(tb: &dyn Taskbar, file: &Path) -> Result<(), String> {
    let _lock = Lock::take(file, LOCK_WAIT)?;
    let mark = Mark::open(file);
    let result = hide_with(tb, file, mark.as_ref());
    if let Some(mark) = mark.filter(|m| m.get().is_some()) {
        keep(file, mark);
    }
    result
}

fn keep_in(tb: &dyn Taskbar, file: &Path) {
    // Whoever holds the lock is hiding or restoring right now: look again next time.
    if let Ok(_lock) = Lock::take(file, Duration::ZERO) {
        keep_with(tb, file);
    }
}

fn restore_in(tb: &dyn Taskbar, file: &Path) -> Result<(), String> {
    let _lock = Lock::take(file, LOCK_WAIT)?;
    let mark = Mark::open(file);
    restore_with(tb, file, mark.as_ref())
}

// ---------------------------------------------------------------- public

/// Hide the Windows taskbar on every monitor. First writes the ORIGINAL state to `state_file`
/// (never overwriting an existing one, which means an earlier run crashed), so it can always be undone.
pub fn hide(state_file: &Path) -> Result<(), String> {
    hide_in(&RealTaskbar, state_file)
}
/// Call a few times a second after `hide`: hides the taskbar again when Explorer has shown it. Quick when there is nothing
/// to do. Once `restore` has put the taskbar back this changes nothing.
pub fn keep_hidden(state_file: &Path) {
    let tb = RealTaskbar;
    if tb.bars().iter().any(|&b| tb.visible(b)) {
        keep_in(&tb, state_file);
    }
}
/// Put the taskbar back exactly as recorded in `state_file` (or to plain visible when the file is missing or damaged),
/// then delete the file. Safe to call at any time, any number of times.
/// Without a file nothing is changed: then it was not hidden by us, or it is back already.
pub fn restore(state_file: &Path) -> Result<(), String> {
    restore_in(&RealTaskbar, state_file)
}
/// The real Windows taskbar is hidden, by us or by another program.
pub fn is_hidden() -> bool {
    let tb = RealTaskbar;
    tb.bars().first().is_some_and(|&main| !tb.visible(main))
}
/// Where the real taskbar of the primary monitor is while it is visible, in physical pixels, and whether it auto-hides.
pub fn visible_place() -> Option<(crate::Rect, bool)> {
    let tb = RealTaskbar;
    let main = *tb.bars().first().filter(|&&main| tb.visible(main))?;
    let _px = PhysicalPixels::enter();
    let mut r = Default::default();
    unsafe { GetWindowRect(sys::hwnd(main), &mut r) }.ok()?;
    let auto_hide = tb.state().is_some_and(|s| s & ABS_AUTOHIDE != 0);
    Some((crate::Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }, auto_hide))
}
/// Block until process `pid` ends, then restore(state_file) if the file still exists. Body of `mac_into_pc.exe --watchdog <pid>`.
pub fn watchdog(pid: u32, state_file: &Path) {
    // Opened while the app still runs, so the mark outlives it.
    let mark = Mark::open(state_file);
    wait_for_exit(pid);
    // Explorer may be down as well, so keep trying for a while.
    after_exit(&RealTaskbar, state_file, mark.as_ref(), pid, 30, Duration::from_secs(1));
}

/// Returns when the program with this id has ended.
pub fn wait_for_exit(pid: u32) {
    loop {
        match unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) } {
            Ok(h) => {
                let process = Handle(h);
                if unsafe { WaitForSingleObject(process.0, INFINITE) } == WAIT_OBJECT_0 {
                    return;
                }
            }
            // Running, but we may not wait on it: look again in a second.
            Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => {}
            Err(_) => return,
        }
        sleep(Duration::from_secs(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
    use std::sync::atomic::AtomicU64;
    use std::sync::MutexGuard;

    /// Another program's Shell_TrayWnd. Only a bug could hand its id to show().
    const OTHER: i64 = 999;
    const AUTO: u32 = ABS_AUTOHIDE;

    struct World {
        bars: Vec<(i64, bool)>,
        state: u32,
        alive: bool,
        ops: usize,
        crash_at: Option<usize>,
        die_at: Option<usize>,
        died: usize,
        dead_for: usize,
        next_id: i64,
        changes: usize,
        touched_other: bool,
        /// It gets busy at this step, for so many steps.
        freeze_at: Option<(usize, usize)>,
        /// Explorer is busy until this step: no answers, and what was asked arrives in order when it wakes.
        busy_until: usize,
        late: Vec<Late>,
    }

    #[derive(Clone, Copy)]
    enum Late {
        State(u32),
        Show(i64, bool),
    }

    /// A taskbar in memory: it can crash the caller, die and come back with new windows, and shuffle threads.
    struct Pretend {
        world: Mutex<World>,
        chaos: AtomicU64,
    }

    impl Pretend {
        fn new(state: u32, visible: bool) -> Pretend {
            let world = World {
                bars: vec![(1, visible), (2, visible)],
                state,
                alive: true,
                ops: 0,
                crash_at: None,
                die_at: None,
                died: 0,
                dead_for: 0,
                next_id: 10,
                changes: 0,
                touched_other: false,
                busy_until: 0,
                freeze_at: None,
                late: Vec::new(),
            };
            Pretend { world: Mutex::new(world), chaos: AtomicU64::new(0) }
        }
        fn shuffled(self, seed: u64) -> Pretend {
            self.chaos.store(seed | 1, Ordering::Relaxed);
            self
        }
        fn world(&self) -> MutexGuard<'_, World> {
            self.world.lock().unwrap_or_else(PoisonError::into_inner)
        }
        /// Every call to the taskbar is one step of time.
        fn step(&self) -> MutexGuard<'_, World> {
            let seed = self.chaos.load(Ordering::Relaxed);
            if seed != 0 {
                let x = seed ^ (seed << 13) ^ (seed >> 7) ^ (seed << 17);
                self.chaos.store(x | 1, Ordering::Relaxed);
                (0..x % 4).for_each(|_| thread::yield_now());
            }
            let mut w = self.world();
            w.ops += 1;
            if w.crash_at == Some(w.ops) {
                w.crash_at = None;
                drop(w);
                // Not panic!(): no message for each of the many planned crashes.
                resume_unwind(Box::new("crash"));
            }
            if w.die_at == Some(w.ops) {
                w.alive = false;
                w.bars.clear();
                w.died = w.ops;
            }
            if let Some((at, long)) = w.freeze_at.filter(|f| f.0 == w.ops) {
                w.busy_until = at + long;
            }
            if w.alive && w.ops >= w.busy_until {
                for late in std::mem::take(&mut w.late) {
                    match late {
                        Late::State(state) => w.state = state & ABS_AUTOHIDE,
                        Late::Show(bar, shown) => {
                            if let Some(b) = w.bars.iter_mut().find(|b| b.0 == bar) {
                                b.1 = shown;
                            }
                        }
                    }
                }
            }
            if !w.alive && w.ops >= w.died + w.dead_for {
                // Explorer starts again: new windows, visible; the auto-hide setting was kept.
                let id = w.next_id;
                w.next_id += 2;
                w.alive = true;
                w.bars = vec![(id, true), (id + 1, true)];
            }
            w
        }
    }

    impl Taskbar for Pretend {
        fn bars(&self) -> Vec<i64> {
            self.step().bars.iter().map(|b| b.0).collect()
        }
        fn visible(&self, bar: i64) -> bool {
            self.step().bars.iter().any(|&(id, shown)| id == bar && shown)
        }
        fn show(&self, bar: i64, visible: bool) {
            let mut w = self.step();
            w.changes += 1;
            w.touched_other |= bar == OTHER;
            if w.ops < w.busy_until {
                w.late.push(Late::Show(bar, visible));
                return;
            }
            if let Some(b) = w.bars.iter_mut().find(|b| b.0 == bar) {
                b.1 = visible;
            }
        }
        fn state(&self) -> Option<u32> {
            let w = self.step();
            (w.alive && w.ops >= w.busy_until).then_some(w.state)
        }
        fn set_state(&self, state: u32) -> bool {
            let mut w = self.step();
            if w.alive && w.ops < w.busy_until {
                w.late.push(Late::State(state));
                return false;
            }
            if w.alive {
                w.changes += 1;
                // Like Windows 11: only the auto-hide bit is reported back.
                w.state = state & ABS_AUTOHIDE;
            }
            w.alive
        }
        fn pause(&self) {
            drop(self.step());
        }
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vt-win-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join("taskbar.json")
    }
    fn clean(file: &Path) {
        if let Some(dir) = file.parent() {
            let _ = fs::remove_dir_all(dir);
        }
    }
    fn mark(file: &Path) -> Mark {
        Mark::open(file).expect("shared memory for the mark")
    }
    /// The app is gone; the watchdog (which holds its own mark) does its work.
    fn quit(p: &Pretend, file: &Path, mark: &Mark) {
        after_exit(p, file, Some(mark), std::process::id(), 8, Duration::ZERO);
    }
    /// The one acceptable end: the real taskbar visible with the user's own auto-hide, nothing of ours left.
    fn assert_back(p: &Pretend, original: u32, file: &Path, mark: &Mark, case: &str) {
        let w = p.world();
        assert!(w.alive && !w.bars.is_empty() && w.bars.iter().all(|b| b.1), "{case}: taskbar not visible");
        assert_eq!(w.state & AUTO, original & AUTO, "{case}: auto-hide changed");
        assert!(!w.touched_other, "{case}: another program's window was touched");
        drop(w);
        assert!(!file.exists(), "{case}: state file left");
        assert_eq!(mark.get(), None, "{case}: mark left");
    }
    fn is_hidden_in(p: &Pretend) -> bool {
        p.world().bars.iter().all(|b| !b.1)
    }

    #[test]
    fn good_state_round_trips() {
        assert_eq!(format_state(1), r#"{"abm_state":1}"#);
        for n in 0..=3 {
            assert_eq!(parse_state(&format_state(n)), Some(n));
        }
    }

    #[test]
    fn damaged_state_is_refused() {
        for bad in ["", "{", "null", "[]", "{}", r#"{"abm_state":"1"}"#, r#"{"abm_state":-1}"#, r#"{"abm_state":99}"#] {
            assert_eq!(parse_state(bad), None, "{bad}");
        }
    }

    #[test]
    fn files_read_as_missing_damaged_or_good() {
        let file = temp("read");
        assert_eq!(read(&file), Record::Missing);
        assert_eq!(write_new(&file, 1), Ok(true));
        assert_eq!(read(&file), Record::State(1));
        for bad in [&b""[..], b"{\"abm_st", &[0xff, 0xfe, 0x00]] {
            fs::write(&file, bad).expect("written");
            assert_eq!(read(&file), Record::Damaged);
        }
        clean(&file);
    }

    #[test]
    fn an_existing_file_is_never_replaced() {
        let file = temp("once");
        assert_eq!(write_new(&file, 1), Ok(true));
        assert_eq!(write_new(&file, 0), Ok(false));
        assert_eq!(read(&file), Record::State(1));
        let left = fs::read_dir(file.parent().expect("dir")).expect("dir").count();
        assert_eq!(left, 1, "a temporary file was left behind");
        clean(&file);
    }

    #[test]
    fn hide_and_restore_keep_the_users_auto_hide() {
        let file = temp("plain");
        let m = mark(&file);
        for original in [0, AUTO] {
            let p = Pretend::new(original, true);
            assert_eq!(hide_in(&p, &file), Ok(()));
            assert!(is_hidden_in(&p));
            assert_eq!(p.world().state, AUTO);
            assert_eq!(read(&file), Record::State(original));
            assert_eq!(m.get(), Some(original));
            // Restoring twice is fine.
            assert_eq!(restore_in(&p, &file), Ok(()));
            assert_eq!(restore_in(&p, &file), Ok(()));
            assert_back(&p, original, &file, &m, "hide, restore");
        }
        clean(&file);
    }

    #[test]
    fn a_crash_at_any_step_of_hide_is_undone_by_the_watchdog() {
        let file = temp("crash-hide");
        let m = mark(&file);
        for original in [0, AUTO] {
            // Up to after the end of hide: "crash after writing the file" and "crash while hidden" are in here.
            for k in 1..=30 {
                let p = Pretend::new(original, true);
                p.world().crash_at = Some(k);
                let _ = catch_unwind(AssertUnwindSafe(|| hide_with(&p, &file, Some(&m))));
                p.world().crash_at = None;
                quit(&p, &file, &m);
                assert_back(&p, original, &file, &m, &format!("crash at {k} of hide"));
            }
        }
        clean(&file);
    }

    #[test]
    fn a_crash_at_any_step_of_restore_is_undone_by_the_watchdog() {
        let file = temp("crash-restore");
        let m = mark(&file);
        for original in [0, AUTO] {
            for k in 1..=30 {
                let p = Pretend::new(original, true);
                assert_eq!(hide_with(&p, &file, Some(&m)), Ok(()));
                let at = p.world().ops + k;
                p.world().crash_at = Some(at);
                let _ = catch_unwind(AssertUnwindSafe(|| restore_with(&p, &file, Some(&m))));
                p.world().crash_at = None;
                quit(&p, &file, &m);
                assert_back(&p, original, &file, &m, &format!("crash at {k} of restore"));
            }
        }
        clean(&file);
    }

    #[test]
    fn the_next_run_picks_up_after_a_crash_while_hidden() {
        let file = temp("next-run");
        let m = mark(&file);
        let p = Pretend::new(AUTO, true);
        assert_eq!(hide_with(&p, &file, Some(&m)), Ok(()));
        m.clear(); // the old process and its watchdog are gone, and their mark with them
        // The next run hides again: the old file is kept, it holds the original.
        assert_eq!(hide_in(&p, &file), Ok(()));
        assert_eq!(read(&file), Record::State(AUTO));
        assert_eq!(restore_in(&p, &file), Ok(()));
        assert_back(&p, AUTO, &file, &m, "next run");
        clean(&file);
    }

    #[test]
    fn damaged_files() {
        let file = temp("damaged");
        let m = mark(&file);
        // Empty file, taskbar visible: shown, and the user's own auto-hide stays as Windows reports it.
        let p = Pretend::new(AUTO, true);
        fs::create_dir_all(file.parent().expect("dir")).expect("dir");
        fs::write(&file, "").expect("written");
        assert_eq!(restore_in(&p, &file), Ok(()));
        assert_back(&p, AUTO, &file, &m, "empty file");
        // Half-written file while hidden by us: the mark still knows the original.
        for original in [0, AUTO] {
            let p = Pretend::new(original, true);
            assert_eq!(hide_in(&p, &file), Ok(()));
            fs::write(&file, "{\"abm_st").expect("written");
            assert_eq!(restore_in(&p, &file), Ok(()));
            assert_back(&p, original, &file, &m, "half-written file");
        }
        // Damaged file and no mark left while hidden: back to plain visible.
        let p = Pretend::new(AUTO, true);
        assert_eq!(hide_with(&p, &file, None), Ok(()));
        fs::write(&file, "\0\0").expect("written");
        assert_eq!(restore_in(&p, &file), Ok(()));
        assert_back(&p, 0, &file, &m, "damaged file without a mark");
        // A damaged file when hiding: put back first, then a fresh record.
        let p = Pretend::new(AUTO, true);
        fs::write(&file, "{").expect("written");
        assert_eq!(hide_in(&p, &file), Ok(()));
        assert_eq!(read(&file), Record::State(AUTO));
        assert_eq!(restore_in(&p, &file), Ok(()));
        assert_back(&p, AUTO, &file, &m, "hide over a damaged file");
        clean(&file);
    }

    #[test]
    fn explorer_dying_in_the_middle_of_restore() {
        let file = temp("explorer");
        let m = mark(&file);
        for original in [0, AUTO] {
            for k in 1..=12 {
                for dead_for in [3, 60, 200] {
                    let p = Pretend::new(original, true);
                    assert_eq!(hide_in(&p, &file), Ok(()));
                    {
                        let mut w = p.world();
                        w.die_at = Some(w.ops + k);
                        w.dead_for = dead_for;
                    }
                    if restore_in(&p, &file).is_err() {
                        assert!(file.exists(), "the file must stay until the taskbar is back");
                    }
                    quit(&p, &file, &m);
                    // Explorer starts again by itself, also when it died after we were done.
                    (0..2 * dead_for + 20).for_each(|_| p.pause());
                    assert_back(&p, original, &file, &m, &format!("explorer died at {k} for {dead_for}"));
                }
            }
        }
        clean(&file);
    }

    #[test]
    fn quit_overlapping_hide_in_thousands_of_orders() {
        let file = temp("race");
        let m = mark(&file);
        for round in 0..2000u64 {
            let original = if round % 2 == 0 { 0 } else { AUTO };
            let p = Pretend::new(original, true).shuffled(round + 1);
            thread::scope(|s| {
                s.spawn(|| hide_in(&p, &file));
                s.spawn(|| restore_in(&p, &file));
            });
            quit(&p, &file, &m);
            assert_back(&p, original, &file, &m, &format!("round {round}"));
        }
        clean(&file);
    }

    #[test]
    fn two_processes_with_one_state_file() {
        let file = temp("two");
        let m = mark(&file);
        for original in [0, AUTO] {
            let p = Pretend::new(original, true).shuffled(7);
            thread::scope(|s| {
                for _ in 0..2 {
                    s.spawn(|| {
                        for _ in 0..200 {
                            let _ = hide_in(&p, &file);
                            let _ = restore_in(&p, &file);
                        }
                    });
                }
            });
            quit(&p, &file, &m);
            assert_back(&p, original, &file, &m, "two processes");
        }
        clean(&file);
    }

    #[test]
    fn a_file_deleted_while_hidden() {
        let file = temp("deleted");
        let m = mark(&file);
        for original in [0, AUTO] {
            let p = Pretend::new(original, true);
            assert_eq!(hide_in(&p, &file), Ok(()));
            fs::remove_file(&file).expect("deleted");
            // The mark outlives the file: the app can still put it back...
            assert_eq!(restore_in(&p, &file), Ok(()));
            assert_back(&p, original, &file, &m, "file deleted, app");
            // ...and so can the watchdog.
            assert_eq!(hide_in(&p, &file), Ok(()));
            fs::remove_file(&file).expect("deleted");
            quit(&p, &file, &m);
            assert_back(&p, original, &file, &m, "file deleted, watchdog");
        }
        clean(&file);
    }

    /// Explorer shows its windows again by itself.
    fn wake(p: &Pretend) {
        p.world().bars.iter_mut().for_each(|b| b.1 = true);
    }
    fn hidden(p: &Pretend) -> bool {
        let w = p.world();
        w.bars.iter().all(|b| !b.1) && w.state == AUTO
    }

    #[test]
    fn what_explorer_shows_again_is_hidden_again() {
        let file = temp("keep");
        let m = mark(&file);
        for original in [0, AUTO] {
            let p = Pretend::new(original, true);
            keep_in(&p, &file);
            assert_eq!(p.world().changes, 0, "nothing is ours before hide()");
            assert_eq!(hide_in(&p, &file), Ok(()));
            let before = p.world().changes;
            keep_in(&p, &file);
            assert_eq!(p.world().changes, before, "still hidden: nothing to do");
            for state in [AUTO, 0] {
                wake(&p);
                p.world().state = state;
                keep_in(&p, &file);
                assert!(hidden(&p), "original {original}, state {state}");
            }
            assert_eq!(restore_in(&p, &file), Ok(()));
            let before = p.world().changes;
            keep_in(&p, &file);
            assert_eq!(p.world().changes, before, "back means back");
            assert_back(&p, original, &file, &m, "after keeping it hidden");
        }
        clean(&file);
    }

    #[test]
    fn keeping_it_hidden_never_wins_over_putting_it_back() {
        let file = temp("keep-race");
        let m = mark(&file);
        for original in [0, AUTO] {
            // Explorer gets busy, or we crash, at any step of looking after it.
            for k in 1..14 {
                for busy in [0, 1, 6, 30, 90] {
                    let p = Pretend::new(original, true);
                    assert_eq!(hide_in(&p, &file), Ok(()));
                    wake(&p);
                    let start = p.world().ops;
                    if busy == 0 {
                        p.world().crash_at = Some(start + k);
                    } else {
                        p.world().freeze_at = Some((start + k, busy));
                    }
                    let _ = catch_unwind(AssertUnwindSafe(|| keep_in(&p, &file)));
                    p.world().crash_at = None;
                    let _ = restore_in(&p, &file);
                    keep_in(&p, &file);
                    quit(&p, &file, &m);
                    (0..200).for_each(|_| p.pause());
                    quit(&p, &file, &m);
                    assert_back(&p, original, &file, &m, &format!("original {original}, step {k}, busy {busy}"));
                }
            }
            // Both at once.
            for seed in 0..200 {
                let p = Pretend::new(original, true).shuffled(seed * 7919 + 1);
                assert_eq!(hide_in(&p, &file), Ok(()));
                wake(&p);
                thread::scope(|s| {
                    s.spawn(|| (0..20).for_each(|_| keep_in(&p, &file)));
                    s.spawn(|| assert_eq!(restore_in(&p, &file), Ok(())));
                });
                assert_back(&p, original, &file, &m, &format!("original {original}, seed {seed}"));
            }
        }
        clean(&file);
    }

    #[test]
    fn a_busy_explorer_answers_later() {
        let file = temp("busy");
        let m = mark(&file);
        for original in [0, AUTO] {
            // Busy from step k on, during the first hide or during a second one after the file was deleted.
            for again in [false, true] {
                for k in 0..25 {
                    for busy in [1, 6, 30, 90] {
                        let case = format!("original {original}, again {again}, busy at {k} for {busy}");
                        let p = Pretend::new(original, true);
                        if again {
                            assert_eq!(hide_in(&p, &file), Ok(()));
                            fs::remove_file(&file).expect("deleted");
                        }
                        // Let k steps pass in peace, then Explorer stops answering.
                        let start = p.world().ops;
                        p.world().busy_until = start + k + busy;
                        if k > 0 {
                            p.world().busy_until = 0;
                            p.world().freeze_at = Some((start + k, busy));
                        }
                        let _ = hide_in(&p, &file);
                        let _ = restore_in(&p, &file);
                        quit(&p, &file, &m);
                        (0..200).for_each(|_| p.pause());
                        quit(&p, &file, &m);
                        assert_back(&p, original, &file, &m, &case);
                    }
                }
            }
        }
        clean(&file);
    }

    /// After a sign-in: Explorer is not there yet or answers nothing. Whoever keeps asking gets it hidden, and all of it back later.
    #[test]
    fn a_busy_explorer_hides_its_taskbar_in_the_end() {
        let file = temp("in-the-end");
        let m = mark(&file);
        for original in [0, AUTO] {
            for busy in [0, 30, 90, 400, 2000] {
                for dead in [0, 50, 500] {
                    let case = format!("original {original}, busy for {busy}, no Explorer for {dead}");
                    let p = Pretend::new(original, true);
                    p.world().busy_until = busy;
                    p.world().dead_for = dead;
                    if dead > 0 {
                        p.world().die_at = Some(2);
                    }
                    let mut tries = 0;
                    while hide_in(&p, &file).is_err() {
                        let _ = restore_in(&p, &file); // as the app does after each failure
                        (0..20).for_each(|_| p.pause());
                        tries += 1;
                        assert!(tries < 200, "{case}: never hidden");
                    }
                    (0..200).for_each(|_| p.pause());
                    keep_in(&p, &file);
                    assert!(p.bars().iter().all(|&b| !p.visible(b)), "{case}: it came back");
                    quit(&p, &file, &m);
                    assert_back(&p, original, &file, &m, &case);
                }
            }
        }
        clean(&file);
    }

    #[test]
    fn two_state_files_and_one_taskbar() {
        let a = temp("folders");
        let b = a.with_file_name("other.json");
        let (ma, mb) = (mark(&a), mark(&b));
        for round in 0..1000u64 {
            let original = if round % 2 == 0 { 0 } else { AUTO };
            let p = Pretend::new(original, true).shuffled(round + 1);
            thread::scope(|s| {
                for file in [&a, &b] {
                    let p = &p;
                    s.spawn(move || {
                        let _ = hide_in(p, file);
                        let _ = restore_in(p, file);
                    });
                }
            });
            quit(&p, &a, &ma);
            quit(&p, &b, &mb);
            assert_back(&p, original, &a, &ma, &format!("round {round}, first"));
            assert_back(&p, original, &b, &mb, &format!("round {round}, second"));
        }
        clean(&a);
    }

    #[test]
    fn an_old_record_is_not_believed_when_the_taskbar_is_back() {
        let file = temp("old-record");
        let m = mark(&file);
        let p = Pretend::new(0, true);
        assert_eq!(write_new(&file, AUTO), Ok(true));
        assert_eq!(restore_in(&p, &file), Ok(()));
        assert_eq!(p.world().changes, 0, "the user has switched auto-hide off since");
        assert_back(&p, 0, &file, &m, "old record");
        clean(&file);
    }

    #[test]
    fn a_late_watchdog_leaves_a_newer_run_alone() {
        let file = temp("late-dog");
        let m = mark(&file);
        let p = Pretend::new(0, true);
        assert_eq!(hide_in(&p, &file), Ok(()));
        after_exit(&p, &file, Some(&m), std::process::id() + 1, 5, Duration::ZERO);
        assert!(is_hidden_in(&p) && file.exists());
        quit(&p, &file, &m);
        assert_back(&p, 0, &file, &m, "its own watchdog");
        clean(&file);
    }

    #[test]
    fn a_taskbar_hidden_by_another_program_is_left_alone() {
        let file = temp("others");
        let m = mark(&file);
        let p = Pretend::new(0, false);
        assert_eq!(hide_in(&p, &file), Err(OTHERS.to_string()));
        assert!(!file.exists() && m.get().is_none());
        assert_eq!(restore_in(&p, &file), Ok(()));
        quit(&p, &file, &m);
        let w = p.world();
        assert_eq!(w.changes, 0);
        assert!(w.bars.iter().all(|b| !b.1) && !w.touched_other);
        drop(w);
        clean(&file);
    }

    #[test]
    fn only_the_real_taskbar_counts() {
        let bar = |hwnd, main, pid, exe: &str| Found { hwnd, main, pid, exe: exe.into() };
        let explorer = "C:\\Windows\\explorer.exe";
        let found = [
            bar(OTHER, true, 7, "C:\\Program Files\\Other\\other.exe"),
            bar(1, true, 5, "c:\\windows\\EXPLORER.EXE"),
            bar(2, false, 5, "C:\\Windows\\explorer.exe"),
            bar(OTHER + 1, false, 7, "C:\\Program Files\\Other\\other.exe"),
        ];
        assert_eq!(pick_real(&found, Some(5), explorer), [1, 2]);
        assert_eq!(pick_real(&found, None, explorer), [1, 2]);
        // The shell is another program, or the real main bar is gone: nothing to touch.
        assert!(pick_real(&found, Some(9), explorer).is_empty());
        assert!(pick_real(&found[2..], Some(5), explorer).is_empty());
    }

    // Reads only: lists windows, sends nothing to them.
    #[test]
    fn real_bars_belong_to_the_shell() {
        let shell = unsafe { GetShellWindow() };
        if shell.is_invalid() {
            return;
        }
        let shell_pid = sys::window_ids(shell).0;
        for bar in real_bars() {
            assert_eq!(sys::window_ids(sys::hwnd(bar)).0, shell_pid);
        }
    }

    #[test]
    fn an_abandoned_lock_is_taken_over_and_a_held_one_waits() {
        let file = temp("lock");
        let f = file.clone();
        // A holder that dies without letting go.
        thread::spawn(move || std::mem::forget(Lock::take(&f, LOCK_WAIT)))
            .join()
            .expect("thread ends");
        let held = Lock::take(&file, Duration::from_millis(500));
        assert!(held.is_ok());
        let f = file.clone();
        let other = thread::spawn(move || Lock::take(&f, Duration::from_millis(50)).is_ok()).join();
        assert!(matches!(other, Ok(false)), "a held lock must not be given out");
        drop(held);
        let f = file.clone();
        assert!(matches!(thread::spawn(move || Lock::take(&f, LOCK_WAIT).is_ok()).join(), Ok(true)));
    }

    #[test]
    fn waiting_ends_with_the_process() {
        let mut child = std::process::Command::new("cmd").args(["/c", "exit"]).spawn().expect("cmd starts");
        wait_for_exit(child.id());
        assert!(matches!(child.try_wait(), Ok(Some(_))));
        wait_for_exit(child.id()); // already gone: returns at once
    }
}
