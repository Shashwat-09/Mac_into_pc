//! What stands behind the lock screen (saver/machine/lock.rs): the keys that would lead away from it, and the flag that tells the
//! helper process to lock Windows when Mac_into_pc dies in front of an open session.
use crate::{background::guard, state::{self, lock, log}};
use std::{
    cell::{Cell, RefCell},
    fs::{self, File},
    io::{Seek, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::{atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering::SeqCst}, Mutex},
    time::Duration,
};
use tauri::AppHandle;
use vt_system::idle;
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetWindowsDirectoryW;
use windows::Win32::System::Threading::{
    GetCurrentThread, GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, SetProcessShutdownParameters, SetThreadPriority, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetAncestor, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, KillTimer, SetTimer, SetWindowsHookExW,
    UnhookWindowsHookEx, GA_ROOTOWNER, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, LLKHF_UP, MSG, WH_KEYBOARD_LL, WM_TIMER,
};

// ---------- both together ----------
/// Before the screen appears. Whether it worked shows in `bare`.
pub fn arm(app: &AppHandle, dir: &Path) {
    guards(dir);
    hold_keys();
    tend(app, dir);
}
fn guards(dir: &Path) {
    ends_last(false);
    STANDS.store(false, SeqCst);
    let flag = FLAG_UP.keep(dir, true);
    if !flag { log("the flag for the lock screen could not be written"); }
    ALONE.store(!flag, SeqCst);
}

/// Again every two seconds: the helper process may have died since. One that cannot be replaced leaves us alone.
pub fn tend(app: &AppHandle, dir: &Path) {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, SeqCst) { return; }
    let (app, dir) = (app.clone(), dir.to_path_buf());
    let thread = std::thread::Builder::new().spawn(move || {
        ALONE.store(is_alone(&FLAG_UP, &dir, || state::helper(&app)), SeqCst);
        BUSY.store(false, SeqCst);
    });
    if thread.is_err() {
        ALONE.store(true, SeqCst);
        BUSY.store(false, SeqCst);
    }
}

/// No flag, or no helper process that would read it. `helper`: it lives, or a new one does.
fn is_alone(flag: &Up, dir: &Path, helper: impl FnOnce() -> bool) -> bool {
    let helped = guard(helper).unwrap_or(false);
    !(flag.keep(dir, false) && helped)
}

/// Windows has locked, or Windows Hello said yes.
pub fn disarm(dir: &Path) {
    TURN.fetch_add(1, SeqCst); // the hook lets everything pass from here on, and goes within a second
    STANDS.store(false, SeqCst);
    FLAG_UP.down();
    clear_flag(dir);
    rank(USUAL);
}

/// When the user signs out or shuts down, Windows ends one program after the other, high numbers first, and each may still stop it
/// because of unsaved work. While Mac_into_pc guards an open session it goes after all of them, and its helper always after Mac_into_pc: or
/// the session would stay, uncovered.
pub fn ends_last(helper: bool) { rank(if helper { 0x100 } else { 0x101 }); }
/// What every program has. Mac_into_pc too while it guards nothing: when one of the others stops the sign-out, it must not be left behind
/// without the programs that draw its pages.
const USUAL: u32 = 0x280;
fn rank(level: u32) {
    if let Err(e) = unsafe { SetProcessShutdownParameters(level, 0) } { log(&format!("Windows may end this program before others: {e}")); }
}

/// Something that must watch over the lock screen is missing.
pub fn bare() -> bool { is_bare(ALONE.load(SeqCst), idle::now(), BEAT.load(SeqCst)) }
fn is_bare(alone: bool, now: u64, beat: u64) -> bool { alone || now.saturating_sub(beat) > SILENT }
static ALONE: AtomicBool = AtomicBool::new(false);

// ---------- the keys ----------
/// The hook of hook.rs is not enough here: with some settings there is none, every change of the settings takes it away for a
/// moment, and Windows may drop it without a word for up to two minutes. This one lives only while the lock screen is up, is set anew
/// every second, which also makes it the first to be asked, and says each time that it lives.
static BEAT: AtomicU64 = AtomicU64::new(0);
/// Counts up with every start and end: a hook of another turn does nothing any more.
static TURN: AtomicU32 = AtomicU32::new(0);
const SILENT: u64 = 3_000;

/// Which keys it keeps. Letters, digits and everything that belongs to typing pass, or no PIN could be entered.
#[derive(Default)]
struct Keys { eaten: Vec<u16> }
#[derive(Clone, Copy, Default)]
struct Held { alt: bool, ctrl: bool, win: bool }

impl Keys {
    fn takes(&mut self, vk: u16, down: bool, held: Held) -> bool {
        let known = self.eaten.iter().position(|k| *k == vk);
        if !down { return known.map(|i| self.eaten.swap_remove(i)).is_some(); } // the release belongs to its press
        if known.is_some() { return true; }
        let take = match VIRTUAL_KEY(vk) {
            VK_LWIN | VK_RWIN | VK_SNAPSHOT => true,
            VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_CONTROL | VK_LCONTROL | VK_RCONTROL | VK_MENU | VK_LMENU | VK_RMENU | VIRTUAL_KEY(0xE8) => false,
            _ if held.win => true, // held since before we came
            VK_TAB | VK_ESCAPE | VK_F4 | VK_SPACE if held.alt => true,
            VK_ESCAPE if held.ctrl => true,
            // Browser, mail and calculator keys start programs. Volume and the keys of a player do not.
            VIRTUAL_KEY(0xA6..=0xAC | 0xB4..=0xB7) => true,
            _ => false,
        };
        if take && self.eaten.len() < 32 { self.eaten.push(vk); }
        take
    }

    /// `astray`: a program behind or over the cover would get it. `again`: it was down already.
    fn keeps(&mut self, vk: u16, down: bool, held: Held, astray: bool, again: bool) -> bool {
        let known = self.eaten.contains(&vk);
        let mut take = self.takes(vk, down, held);
        if down && !known {
            if astray && !take {
                take = true;
                if self.eaten.len() < 32 { self.eaten.push(vk); }
            }
            // Its first press passed, so its release must pass too, or it counts as held for ever.
            if take && again { self.eaten.retain(|k| *k != vk); }
        }
        take
    }
}

/// Where a key goes that is pressed now.
#[derive(Debug, Clone, Copy, PartialEq)]
enum To { Page, Question, Astray }
/// `look`: is this window in front the question of Windows Hello? Only asked when the engine has not seen it yet.
fn goes_to(front: isize, ours: isize, question: isize, asks: bool, look: impl FnOnce() -> bool) -> To {
    if front == 0 { To::Astray } else if front == ours { To::Page } else if front == question || (asks && look()) { To::Question } else { To::Astray }
}
/// A key that our page answers when it hears it. Not those that hold others down or switch, not those for the volume, for players and
/// for the lamp of a laptop, and nothing with Ctrl or Alt: another program may have that for itself.
fn is_said(vk: u16, held: Held) -> bool {
    let silent = VIRTUAL_KEY(vk) == VK_SNAPSHOT || matches!(vk, 0x10..=0x12 | 0x14 | 0x5B..=0x5F | 0x90 | 0x91 | 0xA0..=0xB7 | 0xE8 | 0xFF);
    !(silent || held.alt || held.ctrl || held.win)
}

/// What the engine knows about the window in front, so that the hook is quick: it stands, our window, the window of the question,
/// and whether the question is open.
static STANDS: AtomicBool = AtomicBool::new(false);
static OURS: AtomicIsize = AtomicIsize::new(0);
static QUESTION: AtomicIsize = AtomicIsize::new(0);
static ASKS: AtomicBool = AtomicBool::new(false);
/// When the last key was pressed that our page should have heard.
static TYPED: AtomicU64 = AtomicU64::new(0);

/// From the engine, after every step while the cover stands. Without it every key passes that does not lead away.
pub fn stands(ours: isize, question: isize, asks: bool) {
    OURS.store(ours, SeqCst);
    QUESTION.store(question, SeqCst);
    ASKS.store(asks, SeqCst);
    STANDS.store(true, SeqCst);
}
pub fn typed() -> u64 { TYPED.load(SeqCst) }

thread_local! {
    static KEYS: RefCell<Keys> = RefCell::default();
    static MINE: Cell<u32> = const { Cell::new(0) };
}

fn hold_keys() {
    let turn = TURN.fetch_add(1, SeqCst).wrapping_add(1);
    BEAT.store(idle::now(), SeqCst); // from here it has as long as between two signs of life
    if let Err(e) = std::thread::Builder::new().name("vt-lock-keys".into()).spawn(move || { guard(|| hold(turn)); }) { log(&format!("no thread for the keys: {e}")); }
}

fn hold(turn: u32) {
    MINE.set(turn);
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST); // every key of the PC waits for us
        let mut hook = set_hook();
        let timer = SetTimer(None, 0, 1000, None);
        let mut msg = MSG::default();
        while TURN.load(SeqCst) == turn && timer != 0 && GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if msg.message == WM_TIMER {
                // No key can come in between: they only arrive while this thread waits for messages.
                if let Some(new) = set_hook() { if let Some(old) = hook.replace(new) { let _ = UnhookWindowsHookEx(old); } }
            }
            DispatchMessageW(&msg);
        }
        if timer != 0 { let _ = KillTimer(None, timer); }
        if let Some(old) = hook { let _ = UnhookWindowsHookEx(old); }
    }
}

fn set_hook() -> Option<HHOOK> {
    let hook = unsafe { GetModuleHandleW(None).and_then(|m| SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), Some(m.into()), 0)) };
    if hook.is_ok() { BEAT.store(idle::now(), SeqCst); }
    hook.ok()
}

struct Press { vk: u16, down: bool, held: Held, again: bool }
/// Is this key kept, and should our page have heard it? `ours`: the hook is the one of this lock screen. `stands`: the cover does, so it
/// matters where the key goes. `to` is only asked then: it speaks to Windows, and every key of the PC waits for it. Not while `keys` are
/// held: the next key may come in between.
fn judge(keys: &RefCell<Keys>, p: Press, ours: bool, stands: bool, to: impl FnOnce() -> To) -> (bool, bool) {
    let to = (ours && p.down && stands).then(to);
    let astray = to == Some(To::Astray);
    let take = (ours || !p.down) && keys.try_borrow_mut().is_ok_and(|mut keys| keys.keeps(p.vk, p.down, p.held, astray, p.again));
    (take, is_said(p.vk, p.held) && (astray || (to == Some(To::Page) && !take)))
}

unsafe extern "system" fn hook_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && lp.0 != 0 {
        // SAFETY: for HC_ACTION Windows passes a KBDLLHOOKSTRUCT that is valid during this call.
        let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        let (vk, down) = (k.vkCode as u16, !k.flags.contains(LLKHF_UP));
        let is = |keys: [VIRTUAL_KEY; 2]| keys.into_iter().any(|k| GetAsyncKeyState(k.0 as i32) < 0);
        let held = Held { alt: is([VK_LMENU, VK_RMENU]), ctrl: is([VK_LCONTROL, VK_RCONTROL]), win: is([VK_LWIN, VK_RWIN]) };
        let ours = MINE.try_with(|m| m.get() == TURN.load(SeqCst)).unwrap_or(false);
        let to = || {
            let (front, page) = (GetForegroundWindow().0 as isize, OURS.load(SeqCst));
            let to = goes_to(front, page, QUESTION.load(SeqCst), ASKS.load(SeqCst), || is_question(front, page));
            if to == To::Question { QUESTION.store(front, SeqCst); }
            to
        };
        let press = Press { vk, down, held, again: GetAsyncKeyState(i32::from(vk)) < 0 }; // the state before this key
        let (take, said) = KEYS.try_with(|keys| judge(keys, press, ours, STANDS.load(SeqCst), to)).unwrap_or_default();
        if said { TYPED.store(idle::now(), SeqCst); }
        if take { return LRESULT(1); }
    }
    CallNextHookEx(None, code, wp, lp)
}

// ---------- the window of Windows Hello ----------
/// Does the window in front belong to the question that Windows asks over ours?
pub fn is_question(front: isize, ours: isize) -> bool {
    let h = HWND(front as _);
    of_hello(&program(h), &windows_folder(), ours != 0 && unsafe { GetAncestor(h, GA_ROOTOWNER) }.0 as isize == ours)
}

/// Only programs of Windows itself: the one that asks for PINs, or whatever this Windows puts over our window for it.
fn of_hello(program: &str, windows: &str, over_ours: bool) -> bool {
    let (program, windows) = (program.to_lowercase(), windows.to_lowercase());
    !windows.is_empty() && program.starts_with(&format!("{windows}\\")) && (over_ours || program == format!("{windows}\\system32\\credentialuibroker.exe"))
}

fn windows_folder() -> String {
    let mut b = [0u16; 260];
    let n = unsafe { GetWindowsDirectoryW(Some(&mut b)) } as usize;
    String::from_utf16_lossy(&b[..n.min(b.len())])
}

/// Whole path of the program of a window, "" when Windows does not say.
pub fn program(h: HWND) -> String {
    let (mut pid, mut b, mut n) = (0, [0u16; 520], 520);
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let read = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n);
        let _ = CloseHandle(process);
        if read.is_err() { return String::new(); }
    }
    String::from_utf16_lossy(&b[..(n as usize).min(b.len())])
}

// ---------- the flag ----------
const FLAG: &str = "lock-screen";
/// Tied to one process by its number and the time it started, so the flag of an older run means nothing.
fn words(pid: u32, born: u64) -> String { format!("{pid} {born}") }

fn born(pid: u32) -> Option<u64> {
    let (mut start, mut rest) = (FILETIME::default(), [FILETIME::default(); 3]);
    let [end, kernel, user] = &mut rest;
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let read = GetProcessTimes(process, &mut start, end, kernel, user);
        let _ = CloseHandle(process);
        read.ok()?;
    }
    Some(u64::from(start.dwHighDateTime) << 32 | u64::from(start.dwLowDateTime))
}

/// The flag while it stands, held open: nobody else can delete or change the file then, and to take it back needs nobody's leave.
struct Up(Mutex<(bool, Option<File>)>);
static FLAG_UP: Up = Up(Mutex::new((false, None)));
impl Up {
    /// Does it stand, or need not? `begin`: from now on it must. Else it is only set again when it must stand and does not.
    fn keep(&self, dir: &Path, begin: bool) -> bool {
        let mut up = lock(&self.0);
        up.0 |= begin;
        if up.0 && up.1.is_none() { up.1 = raise(dir); }
        !up.0 || up.1.is_some()
    }
    fn down(&self) {
        let file = std::mem::take(&mut *lock(&self.0)).1;
        let Some(mut file) = file else { return };
        // First the words and then the length, which stays when another program has the file mapped.
        let long = file.metadata().map_or(0, |m| m.len().min(64)) as usize;
        let gone = file.rewind().and_then(|_| file.write_all(&vec![b' '; long]));
        if let Err(e) = gone.and(file.set_len(0)) { log(&format!("the flag of the lock screen could not be emptied: {e}")); }
    }
}

fn raise(dir: &Path) -> Option<File> {
    let me = std::process::id();
    let born = born(me)?;
    let mut file = File::options().write(true).create(true).truncate(true).share_mode(1).open(dir.join(FLAG)).ok()?;
    file.write_all(words(me, born).as_bytes()).ok()?;
    Some(file)
}

fn clear_flag(dir: &Path) {
    let file = dir.join(FLAG);
    if fs::remove_file(&file).is_err() && file.exists() { let _ = fs::write(&file, ""); } // somebody reads it: then it says nothing
}

/// Some PCs never say that they have locked (saver/machine/lock.rs). This file stands on one that does, so that a new run knows it
/// before its first lock.
const SAYS: &str = "says-locked";
pub fn says_locked(dir: &Path) -> bool { dir.join(SAYS).is_file() }
pub fn keep_says_locked(dir: &Path, says: bool) {
    let file = dir.join(SAYS);
    let kept = if says { fs::write(&file, "") } else { fs::remove_file(&file) };
    if let Err(e) = kept.or_else(|e| if says_locked(dir) == says { Ok(()) } else { Err(e) }) { log(&format!("what this PC says about its lock could not be kept: {e}")); }
}

/// The helper process: `new` while its Mac_into_pc lives, `after` when it is gone.
pub struct Dog { pid: u32, born: Option<u64>, file: PathBuf }
impl Dog {
    pub fn new(pid: u32, dir: &Path) -> Dog { Dog { pid, born: born(pid), file: dir.join(FLAG) } }

    /// Did it end while its lock screen stood before an open session?
    fn guarded(&self) -> bool {
        let Ok(text) = fs::read_to_string(&self.file) else { return false };
        match self.born {
            Some(born) => text == words(self.pid, born),
            // It was gone before we could look at it. Then only a flag of this very moment counts.
            None => text.split(' ').next() == Some(&self.pid.to_string()) && fs::metadata(&self.file).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e < Duration::from_secs(60))),
        }
    }

    /// Asks Windows until it has locked. That it took the wish means little: while a screen of its own is up, or the session is
    /// about to end, nothing comes of it. `live`: a new Mac_into_pc is there, so somebody works here again. True when it has locked.
    pub fn after(&self, lock: &dyn Fn() -> Result<(), String>, locked: &dyn Fn() -> bool, live: &dyn Fn() -> bool, wait: &dyn Fn()) -> bool {
        if !self.guarded() { return false; }
        // It may be the flag of a new run by then.
        let done = || locked() && { if self.guarded() { let _ = fs::remove_file(&self.file); } true };
        for n in 0..WISHES {
            match lock() {
                Err(e) if n == 0 => log(&format!("Mac_into_pc ended on its lock screen, and Windows did not lock: {e}")),
                _ => {}
            }
            if done() { return true; }
            wait();
            if done() { return true; }
            if live() { return false; }
        }
        log("Mac_into_pc ended on its lock screen, and Windows did not lock, however often it was asked");
        false
    }
}
/// With the half second of main.rs between them: ten minutes.
const WISHES: u32 = 1_200;

/// Has Windows locked? It says so, but not on every PC. There the user would be locked out again after each sign-in, for ten minutes.
/// So another desktop that comes after a yes and stays is taken for the lock. It may have been Ctrl+Alt+Del all the same: when it is gone,
/// Windows is asked once more, and that is the end. After short ones, which may be a sign-in with the face, `SHORT` times.
pub struct Locks { yes: Cell<bool>, since: Cell<Option<u64>>, left: Cell<u32> }
const STAYS: u64 = 3_000;
const SHORT: u32 = 5;
impl Default for Locks {
    fn default() -> Locks { Locks { yes: Cell::new(false), since: Cell::new(None), left: Cell::new(SHORT) } }
}
impl Locks {
    /// `other`: another desktop has the input, before this wish. A yes to a wish that nobody hears there says nothing.
    pub fn ask(&self, other: bool, lock: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        let said = lock();
        if said.is_ok() && !other { self.yes.set(true); }
        said
    }

    pub fn has(&self, now: u64, locked: bool, other: bool) -> bool {
        if locked { return true; }
        if other {
            if self.yes.get() && self.since.get().is_none() { self.since.set(Some(now)); }
            return false;
        }
        let Some(since) = self.since.take() else { return false };
        self.yes.set(false);
        let left = self.left.get();
        self.left.set(if now.saturating_sub(since) >= STAYS { left.min(2) } else { left }.saturating_sub(1));
        self.left.get() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Held = Held { alt: false, ctrl: false, win: false };
    const ALT: Held = Held { alt: true, ..PLAIN };
    const CTRL: Held = Held { ctrl: true, ..PLAIN };
    const WIN: Held = Held { win: true, ..PLAIN };

    #[test]
    fn what_leads_away_is_kept_and_a_pin_can_be_typed() {
        let mut k = Keys::default();
        for (vk, held) in [(VK_LWIN, PLAIN), (VK_RWIN, CTRL), (VK_TAB, ALT), (VK_ESCAPE, ALT), (VK_ESCAPE, CTRL), (VK_F4, ALT), (VK_SPACE, ALT), (VK_D, WIN), (VK_TAB, WIN), (VK_SNAPSHOT, PLAIN), (VK_LAUNCH_MAIL, PLAIN)] {
            assert!(k.takes(vk.0, true, held), "{vk:?}");
            assert!(k.takes(vk.0, true, PLAIN), "{vk:?}: held on");
            assert!(k.takes(vk.0, false, PLAIN), "{vk:?}: its release");
            assert!(!k.takes(vk.0, false, PLAIN), "{vk:?}: once");
        }
        let typed = (0x30..=0x39).chain(0x41..=0x5A).chain(0x60..=0x69).chain(0xBA..=0xC0);
        for vk in typed {
            for held in [PLAIN, CTRL, ALT, Held { alt: true, ctrl: true, win: false }] {
                assert!(!k.takes(vk, true, held) && !k.takes(vk, false, held), "{vk:#x}");
            }
        }
        for vk in [VK_TAB, VK_ESCAPE, VK_RETURN, VK_BACK, VK_SPACE, VK_LEFT, VK_DELETE, VK_LSHIFT, VK_LMENU, VK_LCONTROL, VK_VOLUME_UP, VK_MEDIA_PLAY_PAUSE] {
            assert!(!k.takes(vk.0, true, PLAIN) && !k.takes(vk.0, false, PLAIN), "{vk:?}");
        }
        assert!(k.eaten.is_empty());
    }

    #[test]
    fn alt_let_go_first_leaves_no_half_tab() {
        let mut k = Keys::default();
        assert!(k.takes(VK_TAB.0, true, ALT));
        assert!(!k.takes(VK_LMENU.0, false, ALT), "the release of a key that passed must pass");
        assert!(k.takes(VK_TAB.0, false, PLAIN));
    }

    #[test]
    fn only_windows_itself_may_ask_over_us() {
        let w = "C:\\Windows";
        assert!(of_hello("C:\\WINDOWS\\System32\\CredentialUIBroker.exe", w, false));
        assert!(of_hello("C:\\Windows\\SystemApps\\Some\\Hello.exe", w, true));
        for (p, over) in [("C:\\Windows\\System32\\cmd.exe", false), ("C:\\Users\\me\\CredentialUIBroker.exe", true), ("C:\\WindowsOld\\System32\\CredentialUIBroker.exe", true), ("", true)] {
            assert!(!of_hello(p, w, over), "{p}");
        }
        assert!(!of_hello("\\system32\\credentialuibroker.exe", "", true));
        assert!(windows_folder().len() > 3);
    }

    /// The old tests know a Windows that has locked the moment it says yes.
    struct Simple(Dog);
    impl Simple {
        fn new(pid: u32, dir: &Path) -> Simple { Simple(Dog::new(pid, dir)) }
        fn after(&self, lock: &dyn Fn() -> Result<(), String>, wait: &dyn Fn()) -> bool {
            let took = Cell::new(false);
            self.0.after(&|| { let said = lock(); took.set(said.is_ok()); said }, &|| took.get(), &|| false, wait)
        }
    }
    fn set_flag(dir: &Path) -> bool { raise(dir).is_some() }

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mac_into_pc-lock-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn mac_into_pc_dies_on_its_lock_screen_and_windows_locks() {
        let (dir, me) = (folder("dies"), std::process::id());
        let (locks, waits) = (Cell::new(0), Cell::new(0));
        let lock = || { locks.set(locks.get() + 1); if locks.get() < 3 { Err("not yet".into()) } else { Ok(()) } };
        let wait = || waits.set(waits.get() + 1);
        let dog = Simple::new(me, &dir);
        assert!(!dog.after(&lock, &wait) && locks.get() == 0, "no flag");
        assert!(set_flag(&dir));
        assert!(dog.after(&lock, &wait));
        assert_eq!((locks.get(), waits.get()), (3, 2), "asked until Windows took it");
        assert!(!dog.after(&lock, &wait), "and only for this once");
        assert!(set_flag(&dir));
        clear_flag(&dir);
        assert!(!dog.after(&lock, &wait), "unlocked before it ended");
        assert!(set_flag(&dir));
        let refused = Cell::new(0);
        assert!(!dog.after(&|| { refused.set(refused.get() + 1); Err("never".into()) }, &|| {}) && refused.get() == WISHES, "it ends");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// The whole way with a real process: it is killed while its flag stands, and only then somebody asks for the lock.
    #[test]
    fn a_process_that_is_killed_on_its_lock_screen() {
        use std::{os::windows::process::CommandExt, process::{Command, Stdio}};
        let dir = folder("killed");
        for unlocked in [false, true] {
            let mut child = Command::new("cmd").args(["/c", "pause"]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(0x0800_0000).spawn().unwrap();
            let pid = child.id();
            let dog = Simple::new(pid, &dir);
            fs::write(dir.join(FLAG), words(pid, born(pid).unwrap())).unwrap();
            if unlocked { clear_flag(&dir); }
            let (tx, rx) = std::sync::mpsc::channel();
            let watch = std::thread::spawn(move || {
                vt_win::taskbar::wait_for_exit(pid);
                let locks = Cell::new(0);
                dog.after(&|| { locks.set(locks.get() + 1); Ok(()) }, &|| {});
                tx.send(locks.get()).unwrap();
            });
            assert!(rx.recv_timeout(Duration::from_millis(400)).is_err(), "not while it lives");
            child.kill().unwrap();
            child.wait().unwrap();
            assert_eq!(rx.recv_timeout(Duration::from_secs(2)), Ok(i32::from(!unlocked)));
            watch.join().unwrap();
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_this_pc_says_about_its_lock_outlives_a_run() {
        let dir = folder("word");
        assert!(!says_locked(&dir), "nothing is known yet");
        for says in [true, true, false, false, true, false] {
            keep_says_locked(&dir, says);
            assert_eq!(says_locked(&dir), says);
        }
        fs::remove_dir(&dir).unwrap(); // nothing else is left behind
        keep_says_locked(&dir, true); // no folder: said in the log, and all goes on
        assert!(!says_locked(&dir));
    }

    #[test]
    fn the_flag_of_an_older_run_locks_nobody_out() {
        let (dir, me) = (folder("old"), std::process::id());
        let never = || -> Result<(), String> { panic!("locked") };
        let dog = Simple::new(me, &dir);
        for old in [words(me, 1), words(me + 4, born(me).unwrap()), String::new(), "rubbish".into(), me.to_string()] {
            fs::write(dir.join(FLAG), &old).unwrap();
            assert!(!dog.after(&never, &|| {}), "{old}");
        }
        // The process was gone before its helper could look: a fresh flag of it counts, an old one does not.
        let late = Dog { pid: me, born: None, file: dir.join(FLAG) };
        assert!(set_flag(&dir) && late.guarded());
        fs::File::options().write(true).open(dir.join(FLAG)).unwrap().set_modified(std::time::SystemTime::now() - Duration::from_secs(300)).unwrap();
        assert!(!late.guarded());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_helper_asks_until_windows_has_locked() {
        let (dir, me) = (folder("until"), std::process::id());
        let dog = Dog::new(me, &dir);
        // Windows says yes each time, but a screen of its own is up, or the session is about to end: it locks at the 90th.
        let (asks, waits) = (Cell::new(0), Cell::new(0));
        let lock = || { asks.set(asks.get() + 1); Ok(()) };
        let wait = || waits.set(waits.get() + 1);
        assert!(set_flag(&dir));
        assert!(dog.after(&lock, &|| asks.get() >= 90, &|| false, &wait));
        assert_eq!((asks.get(), waits.get()), (90, 89));
        assert!(!dir.join(FLAG).exists(), "done: the flag goes");
        // It locks a moment after the wish: seen before it is asked again.
        asks.set(0);
        waits.set(0);
        assert!(set_flag(&dir));
        assert!(dog.after(&lock, &|| waits.get() >= 1, &|| false, &wait));
        assert_eq!(asks.get(), 1, "who signs in quickly is not locked again");
        // Never: it ends, and says so.
        asks.set(0);
        assert!(set_flag(&dir));
        assert!(!dog.after(&lock, &|| false, &|| false, &|| {}));
        assert_eq!(asks.get(), WISHES);
        // A new Mac_into_pc is there after the third: once is always asked, and then it is left alone. So is its flag.
        for (from, most) in [(0, 1), (3, 3)] {
            asks.set(0);
            assert!(set_flag(&dir));
            assert!(!dog.after(&lock, &|| false, &|| asks.get() >= from, &|| {}));
            assert_eq!(asks.get(), most);
        }
        fs::write(dir.join(FLAG), words(me, born(me).unwrap())).unwrap();
        let other = || { fs::write(dir.join(FLAG), "4 5").unwrap(); Ok(()) };
        assert!(dog.after(&other, &|| true, &|| false, &|| {}));
        assert_eq!(fs::read_to_string(dir.join(FLAG)).unwrap(), "4 5", "the flag of another run is not ours to delete");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn nobody_deletes_the_flag_and_nobody_keeps_it() {
        let (dir, me) = (folder("held"), std::process::id());
        let up = Up(Mutex::new((false, None)));
        let dog = Dog::new(me, &dir);
        assert!(up.keep(&dir, false) && !dir.join(FLAG).exists(), "it need not stand");
        assert!(up.keep(&dir, true) && dog.guarded());
        assert!(fs::remove_file(dir.join(FLAG)).is_err() && fs::write(dir.join(FLAG), "").is_err(), "it stands");
        assert!(up.keep(&dir, false) && dog.guarded(), "and the helper can read it");
        // A scanner or a backup has the file open in that very moment, however it shares it. Without sharing it cannot even open it.
        for share in [7, 3] {
            assert!(up.keep(&dir, true) && dog.guarded());
            let reader = File::options().read(true).share_mode(share).open(dir.join(FLAG)).unwrap();
            up.down();
            clear_flag(&dir);
            assert!(!dog.guarded(), "shared as {share}");
            drop(reader);
            assert!(!dog.guarded());
        }
        for share in [1, 0] {
            assert!(up.keep(&dir, true));
            assert!(File::options().read(true).share_mode(share).open(dir.join(FLAG)).is_err());
            up.down();
            clear_flag(&dir);
            assert!(!dog.guarded());
        }
        // Without the file nobody would lock: then it says so, and it stands as soon as it can.
        let gone = dir.join("not there yet");
        assert!(!up.keep(&gone, true));
        fs::create_dir(&gone).unwrap();
        assert!(up.keep(&gone, false));
        up.down();
        assert!(up.keep(&gone, false) && fs::read_to_string(gone.join(FLAG)).unwrap().trim().is_empty(), "a late look does not set it again");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_program_behind_the_cover_gets_no_key() {
        const PAGE: isize = 7;
        const ASKING: isize = 9;
        let never = || -> bool { panic!("looked") };
        assert_eq!(goes_to(PAGE, PAGE, 0, true, never), To::Page);
        assert_eq!(goes_to(ASKING, PAGE, ASKING, true, never), To::Question);
        assert_eq!(goes_to(ASKING, PAGE, 0, true, || true), To::Question, "it came up a moment ago: the first digit of the PIN counts");
        assert_eq!(goes_to(99, PAGE, ASKING, true, || false), To::Astray);
        assert_eq!(goes_to(99, PAGE, 0, false, never), To::Astray, "no question is open");
        assert_eq!(goes_to(0, PAGE, 0, true, never), To::Astray, "nobody has the front");
        assert_eq!(goes_to(0, 0, 0, false, never), To::Astray, "nor has a window of ours that is gone");
        let mut k = Keys::default();
        let all = [VK_MENU, VK_N, VK_C, VK_M, VK_D, VK_RETURN, VK_DOWN, VK_SPACE, VK_TAB, VK_LCONTROL, VK_LSHIFT, VK_VOLUME_UP];
        for vk in all {
            for held in [PLAIN, ALT, CTRL] {
                assert!(k.keeps(vk.0, true, held, true, false), "{vk:?}");
                assert!(k.keeps(vk.0, true, held, true, true), "{vk:?}: held on");
                assert!(k.keeps(vk.0, false, held, false, true), "{vk:?}: its release");
                assert!(k.eaten.is_empty());
            }
        }
        // Pressed for our page, and then another window comes up: the rest is kept from that, but Windows hears that it is let go.
        for vk in [VK_LMENU, VK_A] {
            assert!(!k.keeps(vk.0, true, PLAIN, false, false));
            assert!(k.keeps(vk.0, true, PLAIN, true, true), "{vk:?}: it repeats into that window");
            assert!(!k.keeps(vk.0, false, PLAIN, false, true), "{vk:?}: or it would count as held for ever");
        }
        assert!(!k.keeps(VK_LWIN.0, false, PLAIN, false, true));
        assert!(k.keeps(VK_LWIN.0, true, PLAIN, false, true) && !k.keeps(VK_LWIN.0, false, PLAIN, false, true), "held since before the cover came");
        // For the page all is as before.
        assert!(!k.keeps(VK_A.0, true, PLAIN, false, false) && !k.keeps(VK_A.0, false, PLAIN, false, true));
        assert!(k.keeps(VK_TAB.0, true, ALT, false, false) && k.keeps(VK_TAB.0, false, PLAIN, false, true));
    }

    #[test]
    fn only_keys_that_the_page_answers_count_as_said() {
        for vk in [VK_A, VK_0, VK_RETURN, VK_SPACE, VK_ESCAPE, VK_TAB, VK_LEFT, VK_F5, VK_NUMPAD7] { assert!(is_said(vk.0, PLAIN) && !is_said(vk.0, CTRL) && !is_said(vk.0, ALT), "{vk:?}"); }
        for vk in [VK_SHIFT, VK_RSHIFT, VK_LMENU, VK_CONTROL, VK_LWIN, VK_RWIN, VK_VOLUME_UP, VK_VOLUME_MUTE, VK_MEDIA_PLAY_PAUSE, VK_SNAPSHOT, VK_LAUNCH_MAIL, VK_CAPITAL, VK_NUMLOCK, VK_SLEEP] { assert!(!is_said(vk.0, PLAIN), "{vk:?}"); }
    }

    #[test]
    fn windows_ends_us_after_the_others() {
        use windows::Win32::System::Threading::GetProcessShutdownParameters;
        let level = || { let (mut level, mut flags) = (0, 0); unsafe { GetProcessShutdownParameters(&mut level, &mut flags) }.unwrap(); level };
        let mut was = level();
        assert!(was >= 0x200, "{was:#x}: what every program has");
        for helper in [false, true] {
            ends_last(helper);
            assert!(level() < was && level() >= 0x100, "the helper after Mac_into_pc");
            was = level();
        }
        // Only while it guards an open session: else a sign-out that another program stops leaves it behind without its pages.
        let dir = folder("rank");
        disarm(&dir);
        assert_eq!(level(), USUAL);
        guards(&dir);
        assert!(level() == 0x101 && Dog::new(std::process::id(), &dir).guarded());
        disarm(&dir);
        assert!(level() == USUAL && !dir.join(FLAG).exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A PC on which Mac_into_pc died on its lock screen. Every wish in the open locks it 300 ms later; behind another desktop none is heard. It
    /// `says` "locked" or never does. The user is back `stays` later. How often was he locked out, and did the helper end by itself?
    fn helped(name: &str, says: bool, stays: u64, first: Option<u64>) -> (u32, bool, u64) {
        let (dir, me) = (folder(name), std::process::id());
        assert!(set_flag(&dir));
        let (now, comes, goes) = (Cell::new(0u64), Cell::new(None::<u64>), Cell::new(first)); // `first`: Ctrl+Alt+Del is up until then
        let (locks, is_lock) = (Cell::new(0), Cell::new(false));
        let pass = |ms: u64| for _ in 0..ms / 50 {
            now.set(now.get() + 50);
            if comes.get().is_some_and(|at| now.get() >= at) { comes.set(None); goes.set(Some(now.get() + stays)); is_lock.set(true); locks.set(locks.get() + 1); }
            if goes.get().is_some_and(|at| now.get() >= at) { goes.set(None); is_lock.set(false); }
        };
        let other = || goes.get().is_some();
        let heard = Locks::default();
        let lock = || heard.ask(other(), || { if !other() && comes.get().is_none() { comes.set(Some(now.get() + 300)); } Ok(()) });
        let ended = Dog::new(me, &dir).after(&lock, &|| heard.has(now.get(), says && is_lock.get(), other()), &|| false, &|| pass(500));
        assert_eq!(ended, !dir.join(FLAG).exists(), "the flag goes with it");
        clear_flag(&dir);
        fs::remove_dir_all(&dir).unwrap();
        (locks.get(), ended, now.get())
    }

    #[test]
    fn the_helper_locks_nobody_out_for_ever() {
        for stays in [1_000, 2_000, 4_000, 20_000, 120_000] {
            assert_eq!(helped("says", true, stays, None).0, 1, "{stays}");
            let (locks, ended, _) = helped("never", false, stays, None);
            assert!(ended && locks == if stays < STAYS { SHORT } else { 2 }, "{stays}: {locks} times");
        }
        // Ctrl+Alt+Del is up when Mac_into_pc dies, however long: that is no lock, and the desktop that comes back is locked.
        for up in [500, 3_500, 60_000] {
            for says in [true, false] {
                let (locks, ended, at) = helped("up", says, 10_000, Some(up));
                assert!(ended && (1..=2).contains(&locks) && at > up, "{up}, says {says}: {locks}");
            }
        }
        // It comes after the yes, in the place of the lock: asked once more, and then no more.
        let heard = Locks::default();
        let yes = |other| heard.ask(other, || Ok(())).unwrap();
        yes(false);
        assert!(!heard.has(100, false, true) && !heard.has(9_000, false, true) && !heard.has(9_500, false, false), "gone: ask again");
        assert!(heard.ask(false, || Err("no".into())).is_err() && !heard.has(9_600, false, true) && !heard.has(9_900, false, false), "what Windows refused does not count");
        yes(false);
        assert!(!heard.has(10_000, false, true) && heard.has(10_500, false, false), "the end");
        assert!(Locks::default().has(0, true, true), "Windows says it: nothing else counts");
    }

    #[test]
    fn what_the_hook_makes_of_a_key() {
        let never = || -> To { panic!("asked") };
        let press = |vk: VIRTUAL_KEY, down| Press { vk: vk.0, down, held: PLAIN, again: false };
        let k = RefCell::new(Keys::default());
        // To our page: it passes, and the page should have heard it. Not the key for the volume.
        assert_eq!(judge(&k, press(VK_A, true), true, true, || To::Page), (false, true));
        assert_eq!(judge(&k, press(VK_A, false), true, true, never), (false, false), "its release");
        assert_eq!(judge(&k, press(VK_VOLUME_UP, true), true, true, || To::Page), (false, false));
        // To the question: the PIN.
        assert_eq!(judge(&k, press(VK_1, true), true, true, || To::Question), (false, false));
        // To another program: kept, down and up, and counted as not heard.
        assert_eq!(judge(&k, press(VK_A, true), true, true, || To::Astray), (true, true));
        assert_eq!(judge(&k, press(VK_A, false), true, true, never), (true, false));
        // What leads away is kept from the page as well, and nobody waits for its answer.
        assert_eq!(judge(&k, press(VK_LWIN, true), true, true, || To::Page), (true, false));
        assert_eq!(judge(&k, press(VK_LWIN, false), true, true, never), (true, false));
        // Before the cover stands only what leads away is kept.
        assert_eq!(judge(&k, press(VK_A, true), true, false, never), (false, false));
        assert_eq!(judge(&k, press(VK_LWIN, true), true, false, never), (true, false));
        // A hook of an earlier screen: only the release of what it has kept.
        assert_eq!(judge(&k, press(VK_RWIN, true), false, true, never), (false, false));
        assert_eq!(judge(&k, press(VK_LWIN, false), false, true, never), (true, false));
        // The next key comes while Windows is asked about this one.
        assert_eq!(judge(&k, press(VK_A, true), true, true, || { judge(&k, press(VK_LWIN, true), true, true, || To::Page); To::Astray }), (true, true));
        assert_eq!(k.borrow().eaten.len(), 2);
    }

    #[test]
    fn who_watches_over_it() {
        let dir = folder("watch");
        let up = Up(Mutex::new((false, None)));
        assert!(up.keep(&dir, true));
        assert!(!is_alone(&up, &dir, || true));
        assert!(is_alone(&up, &dir, || false), "no helper");
        assert!(is_alone(&up, &dir, || panic!("inside")), "it stopped on the way");
        up.down();
        clear_flag(&dir);
        let gone = dir.join("not there");
        assert!(!up.keep(&gone, true) && is_alone(&up, &gone, || true), "no flag");
        fs::remove_dir_all(&dir).unwrap();
        assert!(!is_bare(false, 10_000, 10_000 - SILENT) && is_bare(false, 10_001, 10_000 - SILENT), "the hook says nothing any more");
        assert!(is_bare(true, 10_000, 10_000) && !is_bare(false, 5, 9));
    }
}
