//! The Windows tray, seen from our own window.
//!
//! Programs hand their tray icons to the first window of class Shell_TrayWnd. While a `Tray` lives, that is a hidden
//! window of ours: it writes down what it sees, passes every WM_COPYDATA on to Explorer unchanged and gives Explorer's
//! answer back. So Explorer has every icon too, and nothing is lost when Mac_into_pc ends or dies. Only when Explorer is not
//! there, or refuses to add an icon that it still has, do we find the answer ourselves.
//! Commands and private messages (WM_COMMAND, WM_SYSCOMMAND, WM_USER to 0xBFFF) are posted on: whoever sends one gets 0,
//! not Explorer's answer. All other messages end here: requests to close, and registered messages, which mostly go to all
//! windows, so that Explorer gets them itself.
//! While a window of another program is first, icons pass us by; when we have been first again for a while, the list is
//! put right.
use crate::shot::Pixels;
use crate::windows_list::exe_of;
use crate::{pump, sys};
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::io::Write;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;
use std::sync::{mpsc, Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{w, Owned, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, ERROR_ACCESS_DENIED, ERROR_CLASS_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    HBITMAP,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    SHAllocShared, SHFreeShared, SHLockShared, SHUnlockShared, ABM_GETTASKBARPOS, ABM_QUERYPOS, ABM_SETPOS, APPBARDATA,
    NIF_GUID, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_STATE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_SELECT,
    NIS_HIDDEN, NOTIFY_ICON_MESSAGE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowExW, FindWindowW,
    GetIconInfo, GetPropW, PeekMessageW, PostMessageW, RegisterClassW, RegisterWindowMessageW, RemovePropW,
    SendMessageTimeoutW, SendNotifyMessageW, SetPropW, SetTimer, SetWindowPos, HICON, HWND_BOTTOM, HWND_BROADCAST,
    HWND_TOPMOST, ICONINFO, MSG, MSGFLT_ALLOW, PM_NOREMOVE, SET_WINDOW_POS_FLAGS, SC_CLOSE, SMTO_ABORTIFHUNG, SMTO_BLOCK,
    SMTO_ERRORONEXIT, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSENDCHANGING, SWP_NOSIZE, WM_CLOSE, WM_COMMAND, WM_CONTEXTMENU, WM_COPYDATA,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_NULL, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSCOMMAND,
    WM_TIMER, WM_USER, WNDCLASSW, WS_CHILD, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TrayIcon {
    /// Stays the same while the icon lives.
    pub id: String,
    pub tip: String,
    /// Full path of the owning program, "" when it cannot be read.
    pub exe: String,
    /// Changes with every new picture: goes into the address of the picture.
    pub v: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Button { Left, Right, Double }

const GONE: &str = "This icon is not in the tray any more.";
const DEAF: &str = "This icon does not react to clicks.";
const ADMIN: &str = "This program runs as administrator, so Mac_into_pc may not click its icon.";
const FAILED: &str = "Windows did not pass the click on to the program.";
const NO_START: &str = "Mac_into_pc could not open its window for the tray icons.";

// ---------------------------------------------------------------- what programs send

const SIGNATURE: u32 = 0x3475_3423;
/// COPYDATASTRUCT.dwData.
const APP_BAR: usize = 0;
const TRAY_DATA: usize = 1;
/// APPBARDATA as it travels: the same for 32-bit and 64-bit programs.
const APP_BAR_SIZE: usize = 40;

/// One Shell_NotifyIcon call.
#[derive(Debug, Clone, Default, PartialEq)]
struct Notify {
    message: u32,
    hwnd: i64,
    uid: u32,
    guid: Option<u128>,
    /// Only what the call really gives.
    callback: Option<u32>,
    icon: Option<i64>,
    tip: Option<String>,
    hidden: Option<bool>,
    version: Option<u32>,
}

/// Signature, message, then NOTIFYICONDATAW as a 32-bit program has it, also when a 64-bit program sends it. Older
/// versions simply end earlier. The size inside is not used: what counts is what is really there.
fn parse(data: &[u8]) -> Option<Notify> {
    let number = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    // Handles are sign-extended, as Windows does it.
    let handle = |at: usize| number(at).map(|n| i64::from(n as i32));
    if number(0)? != SIGNATURE {
        return None;
    }
    let message = number(4)?;
    let nid = 8;
    let flags = number(nid + 12).unwrap_or(0);
    let has = |flag: u32| flags & flag != 0;
    let tip = || {
        // 64 characters in the oldest version, 128 since.
        let bytes = data.get(nid + 24..)?;
        let text: Vec<u16> = bytes.as_chunks::<2>().0.iter().take(128).map(|c| u16::from_le_bytes(*c)).collect();
        Some(sys::from_wide(&text))
    };
    let hidden = || {
        let (state, mask) = (number(nid + 280)?, number(nid + 284)?);
        (mask & NIS_HIDDEN.0 != 0).then_some(state & NIS_HIDDEN.0 != 0)
    };
    let guid = || Some(u128::from_le_bytes(data.get(nid + 936..nid + 952)?.try_into().ok()?)).filter(|&g| g != 0);
    Some(Notify {
        message,
        hwnd: handle(nid + 4)?,
        uid: number(nid + 8)?,
        guid: if has(NIF_GUID.0) { guid() } else { None },
        callback: if has(NIF_MESSAGE.0) { number(nid + 16) } else { None },
        icon: if has(NIF_ICON.0) { handle(nid + 20) } else { None },
        tip: if has(NIF_TIP.0) { tip() } else { None },
        hidden: if has(NIF_STATE.0) { hidden() } else { None },
        version: if message == NIM_SETVERSION.0 { number(nid + 800) } else { None },
    })
}

/// The same data as a change, for an icon that is there already. Without its balloon, which was shown the first time.
fn as_change(add: &[u8]) -> Vec<u8> {
    let mut data = add.to_vec();
    if let Some(message) = data.get_mut(4..8) {
        message.copy_from_slice(&NIM_MODIFY.0.to_le_bytes());
    }
    if let Some(flags) = data.get_mut(20..24) {
        let without = u32::from_le_bytes([flags[0], flags[1], flags[2], flags[3]]) & !NIF_INFO.0;
        flags.copy_from_slice(&without.to_le_bytes());
    }
    data
}

/// A change that changes nothing: Explorer's answer says whether it has the icon.
fn no_change(e: &Entry) -> Vec<u8> {
    let mut data = vec![0u8; 964];
    let flags = if e.guid.is_some() { NIF_GUID.0 } else { 0 };
    for (at, n) in [(0, SIGNATURE), (4, NIM_MODIFY.0), (8, 956), (12, e.hwnd as u32), (16, e.uid), (20, flags)] {
        data[at..at + 4].copy_from_slice(&n.to_le_bytes());
    }
    data[944..960].copy_from_slice(&e.guid.unwrap_or(0).to_le_bytes());
    data
}

// ---------------------------------------------------------------- the list

struct Entry {
    /// Different for every NIM_ADD, so that an icon added again is not taken for the old one.
    born: u64,
    shown: TrayIcon,
    hwnd: i64,
    uid: u32,
    guid: Option<u128>,
    callback: u32,
    version: u32,
    hidden: bool,
    picture: Option<Pixels>,
}

#[derive(Debug, PartialEq)]
enum Change {
    Nothing,
    Changed,
    /// A new entry, by its `born`.
    Made(u64),
    /// A change to an icon that was added before we were here.
    Unknown,
}

#[derive(Default)]
struct Store {
    icons: Vec<Entry>,
    pictures: u64,
    born: u64,
}

impl Store {
    fn find(&self, n: &Notify) -> Option<usize> {
        self.icons.iter().position(|e| match n.guid {
            Some(_) => e.guid == n.guid,
            None => (e.hwnd, e.uid) == (n.hwnd, n.uid),
        })
    }

    /// `picture` belongs to `n.icon`.
    fn apply(&mut self, n: &Notify, picture: Option<Pixels>) -> Change {
        let at = self.find(n);
        match (n.message, at) {
            (m, _) if m == NIM_ADD.0 => self.put(n, at, picture),
            (m, Some(_)) if m == NIM_MODIFY.0 => self.put(n, at, picture),
            (m, None) if m == NIM_MODIFY.0 => Change::Unknown,
            (m, Some(at)) if m == NIM_DELETE.0 => {
                self.icons.remove(at);
                Change::Changed
            }
            (m, Some(at)) if m == NIM_SETVERSION.0 => {
                self.icons[at].version = n.version.unwrap_or(0);
                Change::Nothing
            }
            _ => Change::Nothing,
        }
    }

    fn put(&mut self, n: &Notify, at: Option<usize>, picture: Option<Pixels>) -> Change {
        if at.is_none() && n.hwnd == 0 {
            return Change::Nothing; // nobody to click for
        }
        let made = at.is_none();
        if made || n.message == NIM_ADD.0 {
            self.born += 1;
        }
        let at = at.unwrap_or_else(|| {
            let id = match n.guid {
                Some(guid) => format!("{guid:032x}"),
                None => format!("{:x}-{:x}", n.hwnd as u32, n.uid),
            };
            let shown = TrayIcon { id, tip: String::new(), exe: String::new(), v: 0 };
            self.icons.push(Entry {
                born: self.born, shown, hwnd: 0, uid: n.uid, guid: n.guid, callback: 0, version: 0, hidden: false, picture: None,
            });
            self.icons.len() - 1
        });
        let e = &mut self.icons[at];
        let before = (e.shown.clone(), e.hidden, e.hwnd);
        if n.message == NIM_ADD.0 {
            e.born = self.born;
        }
        // With a GUID a program may leave out the window: then the old one stays.
        if n.hwnd != 0 {
            if e.hwnd != n.hwnd {
                // New, or a program that started again and is known by its GUID.
                e.hwnd = n.hwnd;
                e.shown.exe = exe_of(sys::window_ids(sys::hwnd(n.hwnd)).0);
            }
            e.uid = n.uid;
        }
        if let Some(callback) = n.callback {
            e.callback = callback;
        }
        if let Some(tip) = &n.tip {
            e.shown.tip = tip.clone();
        }
        if let Some(hidden) = n.hidden {
            e.hidden = hidden;
        }
        if n.icon.is_some() && e.picture != picture {
            self.pictures += 1;
            e.picture = picture;
            e.shown.v = self.pictures;
        }
        match made {
            true => Change::Made(e.born),
            false if before == (e.shown.clone(), e.hidden, e.hwnd) => Change::Nothing,
            false => Change::Changed,
        }
    }

    /// Takes out the entries made as `born`. True when there were some.
    fn take_out(&mut self, born: &[u64]) -> bool {
        let before = self.icons.len();
        self.icons.retain(|e| !born.contains(&e.born));
        self.icons.len() != before
    }

    fn list(&self, alive: impl Fn(i64) -> bool) -> Vec<TrayIcon> {
        self.icons.iter().filter(|e| !e.hidden && alive(e.hwnd)).map(|e| e.shown.clone()).collect()
    }

    /// Takes out the icons of programs that ended without a word. True when there were some.
    fn prune(&mut self, alive: impl Fn(i64) -> bool) -> bool {
        let before = self.icons.len();
        self.icons.retain(|e| alive(e.hwnd));
        self.icons.len() != before
    }

    fn get(&self, id: &str) -> Option<&Entry> {
        self.icons.iter().find(|e| e.shown.id == id)
    }
}

fn alive(hwnd: i64) -> bool {
    sys::is_window(sys::hwnd(hwnd))
}

/// wParam and lParam of the messages that make up a click, as this version of the tray sends them.
fn click_messages(version: u32, uid: u32, button: Button, x: i32, y: i32) -> Vec<(usize, isize)> {
    let (mouse, more): (&[u32], Option<u32>) = match button {
        Button::Left => (&[WM_LBUTTONDOWN, WM_LBUTTONUP], Some(NIN_SELECT)),
        Button::Right => (&[WM_RBUTTONDOWN, WM_RBUTTONUP], Some(WM_CONTEXTMENU)),
        Button::Double => (&[WM_LBUTTONDBLCLK, WM_LBUTTONUP], None),
    };
    let pack = |low: u32, high: u32| (low & 0xffff) | (high << 16);
    let events = mouse.iter().copied().chain(more.filter(|_| version >= 3));
    events
        .map(|event| match version {
            4.. => (pack(x as u32, y as u32) as usize, pack(event, uid) as isize),
            _ => (uid as usize, event as isize),
        })
        .collect()
}

// ---------------------------------------------------------------- pictures

/// Larger pictures are made smaller: nobody shows a tray icon larger than this.
const SIDE: u32 = 32;

/// The pixels of an icon, whoever made it.
fn icon_pixels(icon: HICON) -> Option<Pixels> {
    let mut parts = ICONINFO::default();
    unsafe { GetIconInfo(icon, &mut parts) }.ok()?;
    let (colour, mask) = unsafe { (Owned::new(parts.hbmColor), Owned::new(parts.hbmMask)) };
    if colour.is_invalid() {
        return Some(shrink(black_and_white(read_bitmap(*mask)?)?));
    }
    let mut p = read_bitmap(*colour)?;
    if p.rgba.as_chunks::<4>().0.iter().all(|c| c[3] == 0) {
        // An icon without alpha: its mask says what is see-through (white in the mask).
        let mask = read_bitmap(*mask).filter(|m| (m.w, m.h) == (p.w, p.h))?;
        for (c, m) in p.rgba.as_chunks_mut::<4>().0.iter_mut().zip(mask.rgba.as_chunks::<4>().0) {
            *c = if m[0] != 0 { [0; 4] } else { [c[0], c[1], c[2], 255] };
        }
    }
    Some(shrink(p))
}

/// Without colour, the mask is twice as high: what is see-through, and below it black or white.
fn black_and_white(both: Pixels) -> Option<Pixels> {
    let h = both.h / 2;
    let (mask, ink) = both.rgba.split_at_checked(both.w as usize * h as usize * 4)?;
    let pairs = mask.as_chunks::<4>().0.iter().zip(ink.as_chunks::<4>().0);
    let rgba = pairs
        .flat_map(|(m, i)| if m[0] != 0 && i[0] == 0 { [0; 4] } else { [i[0], i[1], i[2], 255] })
        .collect();
    Some(Pixels { w: both.w, h, rgba })
}

/// At most SIDE on the longer side. The mean of every area, weighted by alpha, so that no edge gets a dark rim.
fn shrink(p: Pixels) -> Pixels {
    let longest = p.w.max(p.h);
    if longest <= SIDE {
        return p;
    }
    let small = |side: u32| (side * SIDE / longest).max(1);
    let (w, h) = (small(p.w), small(p.h));
    let range = |at: u32, new: u32, old: u32| at * old / new..((at + 1) * old).div_ceil(new);
    let mut rgba = Vec::with_capacity(w as usize * h as usize * 4);
    for y in 0..h {
        for x in 0..w {
            let (mut sum, mut alpha, mut count) = ([0u32; 3], 0u32, 0u32);
            for from_y in range(y, h, p.h) {
                for from_x in range(x, w, p.w) {
                    let at = (from_y as usize * p.w as usize + from_x as usize) * 4;
                    let a = u32::from(p.rgba[at + 3]);
                    for (s, c) in sum.iter_mut().zip(&p.rgba[at..at + 3]) {
                        *s += u32::from(*c) * a;
                    }
                    alpha += a;
                    count += 1;
                }
            }
            rgba.extend(sum.map(|s| s.checked_div(alpha).unwrap_or(0) as u8));
            rgba.push((alpha / count.max(1)) as u8);
        }
    }
    Pixels { w, h, rgba }
}

/// RGBA, alpha as Windows left it.
fn read_bitmap(bitmap: HBITMAP) -> Option<Pixels> {
    let mut about = BITMAP::default();
    let got = unsafe { GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some((&raw mut about).cast())) };
    let (w, h) = (about.bmWidth, about.bmHeight);
    if got == 0 || !(1..=1024).contains(&w) || !(1..=2048).contains(&h) {
        return None;
    }
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top line first
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut rgba = vec![0u8; w as usize * h as usize * 4];
    let lines = unsafe {
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(dc, bitmap, 0, h as u32, Some(rgba.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        lines
    };
    if lines != h {
        return None;
    }
    rgba.as_chunks_mut::<4>().0.iter_mut().for_each(|c| c.swap(0, 2)); // BGRA to RGBA
    Some(Pixels { w: w as u32, h: h as u32, rgba })
}

// ---------------------------------------------------------------- who is who

const TRAY_CLASS: PCWSTR = w!("Shell_TrayWnd");
/// On our window: 1 + how many app bar messages Explorer has not answered. Other processes can read it too.
const MARK: PCWSTR = w!("MacIntoPcTray");
/// Where the taskbar buttons live. Programs look for it on the first Shell_TrayWnd to show progress on their button.
const TASKBAND: PCWSTR = w!("TaskbandHWND");

/// The window that Shell_NotifyIcon and SHAppBarMessage talk to. Invalid when there is none.
pub(crate) fn first_tray() -> HWND {
    unsafe { FindWindowW(TRAY_CLASS, None) }.unwrap_or_default()
}

/// Explorer's own tray, wherever it stands: not ours, and not one of another program.
pub(crate) fn explorer_tray() -> Option<HWND> {
    let explorer = format!("{}\\explorer.exe", std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()));
    let mut last = None;
    // The cap only guards against the list changing under us.
    for _ in 0..32 {
        let h = unsafe { FindWindowExW(None, last, TRAY_CLASS, None) }.ok()?;
        let pid = sys::window_ids(h).0;
        if !sys::is_ours(pid) && exe_of(pid).eq_ignore_ascii_case(&explorer) {
            return Some(h);
        }
        last = Some(h);
    }
    None
}

/// None: not the tray window of a Mac_into_pc. Else how many app bar messages were lost on the way to Explorer.
pub(crate) fn lost(h: HWND) -> Option<usize> {
    if h.is_invalid() {
        return None;
    }
    (unsafe { GetPropW(h, MARK) }.0 as usize).checked_sub(1)
}

/// SHAppBarMessage says 0 for "no" and for "Explorer did not answer" alike. This tells them apart. `first` and `before`:
/// first_tray() and its lost() from before the question.
pub(crate) fn answered(first: HWND, before: Option<usize>) -> bool {
    match before {
        Some(_) => lost(first) == before,
        // Explorer's was first. Ours may have come in between.
        None => lost(first_tray()).unwrap_or(0) == 0,
    }
}

/// Held for reading while this process asks Explorer something: our window must not take the first place in between.
pub(crate) static ASKING: RwLock<()> = RwLock::new(());

/// SHAppBarMessage for a window of our own process would share its memory with this process only, and Explorer could
/// not read it. So this says to Explorer what SHAppBarMessage says when no other window stands in between.
/// None: no answer.
pub(crate) fn ask_directly(explorer: HWND, message: u32, data: &mut APPBARDATA) -> Option<usize> {
    let pid = sys::window_ids(explorer).0;
    // APPBARDATA with a 32-bit handle, message, shared copy for the answer, and the process that may read it.
    let rc = data.rc;
    let mut bytes = Vec::with_capacity(64);
    for n in [APP_BAR_SIZE as u32, sys::raw(data.hWnd) as u32, data.uCallbackMessage, data.uEdge] {
        bytes.extend(n.to_le_bytes());
    }
    for n in [rc.left, rc.top, rc.right, rc.bottom] {
        bytes.extend(n.to_le_bytes());
    }
    bytes.extend((data.lParam.0 as i64).to_le_bytes());
    let shared = if [ABM_QUERYPOS, ABM_SETPOS, ABM_GETTASKBARPOS].contains(&message) {
        let shared = unsafe { SHAllocShared(Some(bytes.as_ptr().cast()), APP_BAR_SIZE as u32, pid) };
        if shared.is_invalid() {
            return None;
        }
        shared
    } else {
        HANDLE::default()
    };
    bytes.extend(u64::from(message).to_le_bytes());
    bytes.extend((shared.0 as u64).to_le_bytes());
    bytes.extend(u64::from(pid).to_le_bytes());
    let d = COPYDATASTRUCT { dwData: APP_BAR, cbData: bytes.len() as u32, lpData: bytes.as_mut_ptr().cast() };
    let mut answer = 0usize;
    let how = SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT;
    let lp = LPARAM(&raw const d as isize);
    let sent = unsafe { SendMessageTimeoutW(explorer, WM_COPYDATA, WPARAM(0), lp, how, PATIENCE_MS, Some(&mut answer)) };
    let mut read = shared.is_invalid();
    if !shared.is_invalid() {
        unsafe {
            let copy = SHLockShared(shared, pid);
            if !copy.is_null() {
                // SAFETY: APP_BAR_SIZE bytes were shared above.
                let b = std::slice::from_raw_parts(copy.cast::<u8>(), APP_BAR_SIZE);
                let number = |at: usize| i32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
                data.uEdge = number(12) as u32;
                data.rc = RECT { left: number(16), top: number(20), right: number(24), bottom: number(28) };
                read = true;
                let _ = SHUnlockShared(copy);
            }
            let _ = SHFreeShared(shared, pid);
        }
    }
    (sent.0 != 0 && read).then_some(answer)
}

// ---------------------------------------------------------------- the first place

/// Lost this often within CONTEST: another program wants it too. No fight: we come back after REST.
const LOSSES: usize = 3;
const CONTEST: Duration = Duration::from_secs(10);
const REST: Duration = Duration::from_secs(60);
/// Behind for longer than this, we have missed something.
const MISSED: Duration = Duration::from_secs(5);
/// It is put right when we have been first for so long without a break, and not more often than this: every program and
/// Mac_into_pc itself react to the broadcast.
const SETTLED: Duration = Duration::from_secs(10);
const PAUSE: Duration = Duration::from_secs(600);
/// Between two raises in front of Explorer.
const BREATH: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Front { Us, Explorer, Other }

#[derive(Debug, PartialEq)]
enum Step {
    Nothing,
    Raise,
    /// From now on we rest.
    Rest,
    /// Look for what we have missed.
    Repair,
}

#[derive(Default)]
struct Place {
    /// First when last seen, or just raised.
    had: bool,
    raised: Option<Instant>,
    first: Option<Instant>,
    behind: Option<Instant>,
    missed: bool,
    called: Option<Instant>,
    losses: Vec<Instant>,
    rest: Option<Instant>,
}

impl Place {
    fn look(&mut self, front: Front, now: Instant) -> Step {
        let past = |at: Option<Instant>, time: Duration| at.is_none_or(|at| now.duration_since(at) >= time);
        if front == Front::Us {
            self.had = true;
            self.missed |= self.behind.take().is_some_and(|since| now.duration_since(since) > MISSED);
            let first = *self.first.get_or_insert(now);
            if self.missed && past(Some(first), SETTLED) && past(self.called, PAUSE) {
                self.called(now);
                return Step::Repair;
            }
            return Step::Nothing;
        }
        self.first = None;
        self.behind.get_or_insert(now);
        let had = std::mem::take(&mut self.had);
        if front == Front::Explorer {
            // It started again, or shows its taskbar. No rival.
            return if past(self.raised, BREATH) { Step::Raise } else { Step::Nothing };
        }
        if self.rest.is_some_and(|until| now < until) {
            return Step::Nothing;
        }
        if had {
            self.losses.retain(|&at| now.duration_since(at) < CONTEST);
            self.losses.push(now);
            if self.losses.len() >= LOSSES {
                self.losses.clear();
                self.rest = Some(now + REST);
                return Step::Rest;
            }
        }
        Step::Raise
    }

    fn raised(&mut self, now: Instant) {
        self.had = true;
        self.raised = Some(now);
    }

    /// All programs were asked for their icons.
    fn called(&mut self, now: Instant) {
        self.called = Some(now);
        self.behind = None;
        self.missed = false;
    }
}

// ---------------------------------------------------------------- our window

/// How long Explorer may take for one message.
const PATIENCE_MS: u32 = 2000;
/// How long a drop waits for the thread. If Explorer hangs, the thread ends by itself a little later.
const FAREWELL: Duration = Duration::from_millis(1500);
const TICK: usize = 1;
const STAY: SET_WINDOW_POS_FLAGS =
    SET_WINDOW_POS_FLAGS(SWP_NOMOVE.0 | SWP_NOSIZE.0 | SWP_NOACTIVATE.0 | SWP_NOSENDCHANGING.0);

type Shared = Arc<Mutex<Store>>;
fn lock(store: &Mutex<Store>) -> MutexGuard<'_, Store> {
    store.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Tests use a class of their own and a stand-in for Explorer, so that no program notices them.
#[derive(Clone, Copy)]
struct Plan {
    class: PCWSTR,
    broadcast: bool,
    /// Some(0): nobody there.
    stand_in: Option<i64>,
}
// SAFETY: the class name is a literal.
unsafe impl Send for Plan {}

enum Passed { Answer(usize), Silence, Nobody }

/// Lives on the tray thread, which takes one message after the other, also while it waits for Explorer. The lock is not
/// held during that wait: other threads read the list.
struct Host {
    window: HWND,
    plan: Plan,
    created: u32,
    explorer: Cell<HWND>,
    lost: Cell<usize>,
    /// The broadcast is still to be made: not before we are first, or the icons would pass us by.
    call: Cell<bool>,
    place: RefCell<Place>,
    /// The log knows about the other program.
    said: Cell<bool>,
    store: Shared,
    on_change: Box<dyn Fn()>,
}

impl Host {
    fn on(&self, message: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        match message {
            WM_COPYDATA => return Some(LRESULT(self.copy_data(wp, lp))),
            WM_TIMER if wp.0 == TICK => {
                self.look_after();
                let gone = lock(&self.store).prune(alive);
                if gone {
                    self.tell();
                }
                return Some(LRESULT(0));
            }
            // Would destroy the window. Not passed on: Explorer would ask whether to shut down the PC.
            WM_CLOSE => return Some(LRESULT(0)),
            WM_SYSCOMMAND if wp.0 & 0xfff0 == SC_CLOSE as usize => return Some(LRESULT(0)),
            // Explorer started again, and its new window may stand before ours.
            m if m == self.created => self.look_after(),
            // "Show the desktop", the start menu and what else scripts ask of the taskbar.
            WM_COMMAND | WM_SYSCOMMAND | WM_USER..=0xbfff => {
                if let Some(explorer) = self.explorer() {
                    let _ = unsafe { PostMessageW(Some(explorer), message, wp, lp) };
                }
                return Some(LRESULT(0));
            }
            _ => {}
        }
        None
    }

    fn copy_data(&self, wp: WPARAM, lp: LPARAM) -> isize {
        let data = lp.0 as *const COPYDATASTRUCT;
        if data.is_null() {
            return 0;
        }
        // SAFETY: Windows copied structure and content for us; they stay until we answer.
        let (kind, bytes) = unsafe {
            let d = &*data;
            let empty = d.lpData.is_null() || d.cbData == 0;
            (d.dwData, if empty { &[][..] } else { std::slice::from_raw_parts(d.lpData.cast::<u8>(), d.cbData as usize) })
        };
        let notify = if kind == TRAY_DATA { parse(bytes) } else { None };
        // Now, while the sender waits: later it may destroy its icon.
        let picture = notify.as_ref().and_then(|n| icon_pixels(HICON(n.icon.filter(|&i| i != 0)? as isize as *mut _)));
        let change = notify.as_ref().map_or(Change::Nothing, |n| lock(&self.store).apply(n, picture.clone()));
        if change == Change::Changed {
            self.tell();
        }
        let mut passed = self.pass_on(wp, lp);
        if let Some(n) = &notify {
            if n.message == NIM_ADD.0 && matches!(passed, Passed::Answer(0)) {
                // After our broadcast Explorer still has the icon and wants no second one. A program that hears "no" would
                // not go on to NIM_SETVERSION, so ask in another way whether it is there.
                passed = match self.send_data(wp, &as_change(bytes)) {
                    Passed::Answer(1..) => Passed::Answer(1),
                    other => other,
                };
            }
            let different = match (change, &passed) {
                (Change::Made(born), Passed::Answer(0)) => {
                    lock(&self.store).take_out(&[born]); // really refused; nobody was told of it yet
                    false
                }
                (Change::Made(_), _) => true,
                // Explorer knows it, so it is a real icon.
                (Change::Unknown, Passed::Answer(1..)) => lock(&self.store).put(n, None, picture) != Change::Nothing,
                _ => false,
            };
            if different {
                self.tell();
            }
        }
        match passed {
            Passed::Answer(answer) => return answer as isize,
            Passed::Nobody => {
                // As Explorer would: no to changes of an icon that was never added.
                let yes = |n: &Notify| match NOTIFY_ICON_MESSAGE(n.message) {
                    NIM_DELETE => true,
                    NIM_ADD | NIM_MODIFY | NIM_SETVERSION => lock(&self.store).find(n).is_some(),
                    _ => false,
                };
                if notify.as_ref().is_some_and(yes) {
                    return 1;
                }
            }
            Passed::Silence => {}
        }
        if kind == APP_BAR {
            self.lost.set(self.lost.get() + 1);
            self.mark();
        }
        0
    }

    fn send_data(&self, wp: WPARAM, bytes: &[u8]) -> Passed {
        let d = COPYDATASTRUCT { dwData: TRAY_DATA, cbData: bytes.len() as u32, lpData: bytes.as_ptr() as *mut _ };
        self.pass_on(wp, LPARAM(&raw const d as isize))
    }

    /// One WM_COPYDATA.
    fn pass_on(&self, wp: WPARAM, lp: LPARAM) -> Passed {
        let Some(explorer) = self.explorer() else { return Passed::Nobody };
        let mut answer = 0usize;
        // SMTO_BLOCK: the next message waits until this one is answered. Else they pile up inside each other, Windows
        // answers 0 for us when more than 31 programs call at once, and every one of them starts the time limit again.
        let how = SMTO_BLOCK | SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT;
        let sent = unsafe { SendMessageTimeoutW(explorer, WM_COPYDATA, wp, lp, how, PATIENCE_MS, Some(&mut answer)) };
        match sent.0 {
            0 if !sys::is_window(explorer) => Passed::Nobody,
            0 => Passed::Silence,
            _ => Passed::Answer(answer),
        }
    }

    fn explorer(&self) -> Option<HWND> {
        if let Some(raw) = self.plan.stand_in {
            return Some(sys::hwnd(raw)).filter(|&h| sys::is_window(h));
        }
        let known = self.explorer.get();
        if sys::is_window(known) && sys::class_name(known) == "Shell_TrayWnd" {
            return Some(known);
        }
        let found = explorer_tray();
        self.explorer.set(found.unwrap_or_default());
        found
    }

    fn mark(&self) {
        let _ = unsafe { SetPropW(self.window, MARK, Some(HANDLE((self.lost.get() + 1) as *mut _))) };
    }

    /// First in line, and with the same taskbar buttons as Explorer's.
    fn look_after(&self) {
        if self.plan.stand_in.is_some() {
            return;
        }
        let front = match first_tray() {
            h if h == self.window => Front::Us,
            h if self.explorer() == Some(h) => Front::Explorer,
            _ => Front::Other,
        };
        // Borrowed for this line only: the broadcast below comes back here.
        let step = self.place.borrow_mut().look(front, Instant::now());
        match step {
            Step::Nothing => {}
            Step::Raise => self.raise(),
            Step::Rest => {
                if !self.said.replace(true) {
                    let _ = writeln!(std::io::stderr(), "mac_into_pc: another program wants the place of the tray too, so its icons may be missing.");
                }
            }
            Step::Repair => {
                self.check();
                self.call.set(self.plan.broadcast);
            }
        }
        unsafe {
            let theirs = self.explorer().map(|e| GetPropW(e, TASKBAND)).unwrap_or_default();
            if theirs != GetPropW(self.window, TASKBAND) {
                if theirs.is_invalid() {
                    let _ = RemovePropW(self.window, TASKBAND);
                } else {
                    let _ = SetPropW(self.window, TASKBAND, Some(theirs));
                }
            }
            if self.call.get() && first_tray() == self.window {
                self.call.set(false);
                self.place.borrow_mut().called(Instant::now());
                // As after a start of Explorer: every program adds its icons again.
                let _ = SendNotifyMessageW(HWND_BROADCAST, self.created, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn raise(&self) {
        // Busy: at the next tick.
        let Ok(_free) = ASKING.try_write() else { return };
        // Once makes it topmost, but behind Explorer's; the second time puts it in front.
        for _ in 0..2 {
            if first_tray() != self.window {
                let _ = unsafe { SetWindowPos(self.window, Some(HWND_TOPMOST), 0, 0, 0, 0, STAY) };
            }
        }
        self.place.borrow_mut().raised(Instant::now());
    }

    /// Takes out what was deleted while we were not first. The broadcast only brings back what was added.
    fn check(&self) {
        let icons: Vec<_> = lock(&self.store).icons.iter().map(|e| (e.born, e.hwnd, no_change(e))).collect();
        let (mut gone, mut there) = (Vec::new(), false);
        for (born, hwnd, data) in icons {
            match self.send_data(WPARAM(hwnd as usize), &data) {
                Passed::Answer(0) => gone.push(born),
                Passed::Answer(_) => there = true,
                Passed::Silence | Passed::Nobody => break,
            }
        }
        // Not one yes: perhaps Explorer says no to every empty change.
        let different = there && lock(&self.store).take_out(&gone);
        if different {
            self.tell();
        }
    }

    fn tell(&self) {
        // A panic over there must not keep the message from Explorer.
        let _ = catch_unwind(AssertUnwindSafe(|| (self.on_change)()));
    }
}

thread_local! {
    static HOST: RefCell<Option<Rc<Host>>> = const { RefCell::new(None) };
}

unsafe extern "system" fn tray_proc(h: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let host = HOST.try_with(|host| host.try_borrow().ok()?.clone()).ok().flatten();
    if let Some(host) = host.filter(|host| host.window == h) {
        match catch_unwind(AssertUnwindSafe(|| host.on(message, wp, lp))) {
            Ok(Some(answer)) => return answer,
            Ok(None) => {}
            Err(_) => return LRESULT(0),
        }
    }
    unsafe { DefWindowProcW(h, message, wp, lp) }
}

unsafe extern "system" fn child_proc(h: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, message, wp, lp) }
}

/// Destroyed on its own thread when the message loop ends.
struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            // Behind Explorer's first, then answer who is already waiting: so nobody asks a window that is going away.
            let _ = SetWindowPos(self.0, Some(HWND_BOTTOM), 0, 0, 0, 0, STAY);
            let _ = PeekMessageW(&mut MSG::default(), None, WM_NULL, WM_NULL, PM_NOREMOVE);
            let _ = RemovePropW(self.0, TASKBAND);
            let _ = RemovePropW(self.0, MARK);
            let _ = DestroyWindow(self.0);
        }
        let _ = HOST.try_with(|host| host.try_borrow_mut().map(|mut host| host.take()));
    }
}

fn open(plan: Plan, store: Shared, on_change: Box<dyn Fn()>) -> Result<Window, String> {
    unsafe {
        let instance = GetModuleHandleW(None).map_err(|_| NO_START)?.into();
        type Proc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;
        let register = |name: PCWSTR, proc: Proc| {
            let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: instance, lpszClassName: name, ..Default::default() };
            RegisterClassW(&class) != 0 || GetLastError() == ERROR_CLASS_ALREADY_EXISTS
        };
        let notify_class = w!("TrayNotifyWnd");
        if !register(plan.class, tray_proc) || !register(notify_class, child_proc) {
            return Err(NO_START.into());
        }
        // Not topmost yet: it takes the first place in look_after, when it is ready to pass things on.
        let style = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let window = CreateWindowExW(style, plan.class, None, WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None)
            .map_err(|_| NO_START)?;
        let guard = Window(window);
        let host = Rc::new(Host {
            window, plan, store, on_change,
            created: RegisterWindowMessageW(w!("TaskbarCreated")),
            explorer: Cell::default(),
            lost: Cell::new(0),
            call: Cell::new(plan.broadcast),
            place: RefCell::default(),
            said: Cell::new(false),
        });
        HOST.with(|h| *h.borrow_mut() = Some(host.clone()));
        host.mark();
        // Also from programs with fewer rights than ours.
        ChangeWindowMessageFilterEx(window, WM_COPYDATA, MSGFLT_ALLOW, None).map_err(|_| NO_START)?;
        CreateWindowExW(Default::default(), notify_class, None, WS_CHILD, 0, 0, 0, 0, Some(window), None, Some(instance), None)
            .map_err(|_| NO_START)?;
        if SetTimer(Some(window), TICK, 1000, None) == 0 {
            return Err(NO_START.into());
        }
        host.look_after();
        Ok(guard)
    }
}

/// Collects the tray icons while it lives.
pub struct Tray {
    store: Shared,
    stop: Option<pump::Stop>,
}

/// `on_change` runs on the tray thread while a program waits for its answer: it must be quick.
pub fn start(on_change: impl Fn() + Send + 'static) -> Result<Tray, String> {
    launch(Plan { class: TRAY_CLASS, broadcast: true, stand_in: None }, on_change)
}

fn launch(plan: Plan, on_change: impl Fn() + Send + 'static) -> Result<Tray, String> {
    let store = Shared::default();
    let theirs = store.clone();
    let stop = pump::spawn("mac_into_pc tray", move || {
        let plan = plan; // whole, not its fields one by one
        open(plan, theirs, Box::new(on_change))
    })?;
    Ok(Tray { store, stop: Some(stop) })
}

impl Tray {
    /// In the order they came. Without hidden icons and those of programs that are gone.
    pub fn list(&self) -> Vec<TrayIcon> {
        lock(&self.store).list(alive)
    }

    pub fn picture(&self, id: &str) -> Option<Pixels> {
        lock(&self.store).get(id)?.picture.clone()
    }

    /// `x`, `y`: where the menu of the icon may open. Never waits for the program.
    pub fn click(&self, id: &str, button: Button, x: i32, y: i32) -> Result<(), String> {
        let (hwnd, callback, messages) = {
            let store = lock(&self.store);
            let e = store.get(id).ok_or(GONE)?;
            (sys::hwnd(e.hwnd), e.callback, click_messages(e.version, e.uid, button, x, y))
        };
        if !sys::is_window(hwnd) {
            return Err(GONE.into());
        }
        if callback == 0 {
            return Err(DEAF.into());
        }
        // So that its window or menu may come to the front. Refused when we are not in front ourselves: then it does not.
        let _ = unsafe { AllowSetForegroundWindow(sys::window_ids(hwnd).0) };
        for (wp, lp) in messages {
            unsafe { PostMessageW(Some(hwnd), callback, WPARAM(wp), LPARAM(lp)) }
                .map_err(|e| if e.code() == ERROR_ACCESS_DENIED.to_hresult() { ADMIN } else { FAILED })?;
        }
        Ok(())
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        let Some(stop) = self.stop.take() else { return };
        let (tx, rx) = mpsc::channel();
        let ending = thread::Builder::new().name("mac_into_pc tray end".into()).spawn(move || {
            stop();
            let _ = tx.send(());
        });
        if ending.is_ok() {
            let _ = rx.recv_timeout(FAREWELL);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::taskbar::ask_explorer;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use windows::Win32::UI::Shell::{
        Shell_NotifyIconGetRect, Shell_NotifyIconW, ABE_TOP, ABM_GETSTATE, NIM_SETFOCUS,
        NOTIFYICONDATAW, NOTIFYICONIDENTIFIER, NOTIFYICON_VERSION_4,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, LoadIconW, SendMessageW, HWND_MESSAGE, IDI_APPLICATION, PM_REMOVE, SC_TASKLIST, WM_APP,
    };

    const ALL: u32 = NIF_MESSAGE.0 | NIF_ICON.0 | NIF_TIP.0 | NIF_STATE.0 | NIF_GUID.0;
    const GUID: u128 = 0x0f0e_0d0c_0b0a_0908_0706_0504_0302_0100;

    /// The newest version, every field filled in: 8 + 956 bytes.
    fn full(message: u32, flags: u32) -> Vec<u8> {
        let mut b = vec![0u8; 964];
        let mut put = |at: usize, n: u32| b[at..at + 4].copy_from_slice(&n.to_le_bytes());
        put(0, SIGNATURE);
        put(4, message);
        put(8, 0xffff_ffff); // the size inside is not to be trusted
        put(12, 0x8000_1234); // sign-extended
        put(16, 7);
        put(20, flags);
        put(24, 0x8001);
        put(28, 0x5678);
        put(8 + 280, 1);
        put(8 + 284, 3);
        put(8 + 800, 4);
        for (i, c) in "Volume: 40%".encode_utf16().enumerate() {
            b[32 + i * 2..34 + i * 2].copy_from_slice(&c.to_le_bytes());
        }
        b[8 + 936..8 + 952].copy_from_slice(&GUID.to_le_bytes());
        b
    }

    fn note(message: NOTIFY_ICON_MESSAGE, hwnd: i64, uid: u32) -> Notify {
        Notify { message: message.0, hwnd, uid, ..Default::default() }
    }

    fn dot(shade: u8) -> Option<Pixels> {
        Some(Pixels { w: 1, h: 1, rgba: vec![shade; 4] })
    }

    #[test]
    fn every_known_size_is_read() {
        let data = full(NIM_ADD.0, ALL);
        // The versions of Windows 95, 2000, XP and Vista, as 32-bit programs have them.
        for size in [152, 936, 952, 956] {
            let n = parse(&data[..8 + size]).expect("tray data");
            assert_eq!((n.message, n.hwnd, n.uid), (NIM_ADD.0, 0x8000_1234u32 as i32 as i64, 7));
            assert_eq!((n.callback, n.icon), (Some(0x8001), Some(0x5678)));
            assert_eq!(n.tip.as_deref(), Some("Volume: 40%"));
            assert_eq!(n.hidden, (size >= 288).then_some(true), "{size}");
            assert_eq!(n.guid, (size >= 952).then_some(GUID), "{size}");
            assert_eq!(n.version, None);
        }
        let n = parse(&full(NIM_SETVERSION.0, 0)).expect("tray data");
        assert_eq!((n.version, n.tip, n.callback, n.icon, n.guid, n.hidden), (Some(4), None, None, None, None, None));
        // A tip without an end, in the short and in the long version.
        let mut endless = full(NIM_ADD.0, NIF_TIP.0);
        endless[32..32 + 256].fill(b'a');
        assert_eq!(parse(&endless).and_then(|n| n.tip).map(|t| t.chars().count()), Some(128));
        assert_eq!(parse(&endless[..160]).and_then(|n| n.tip).map(|t| t.chars().count()), Some(64));
    }

    #[test]
    fn damaged_data_never_panics() {
        let good = full(NIM_ADD.0, ALL);
        let mut noise = 0x1234_5678u32;
        for len in 0..=1000usize {
            let mut cut = good.clone();
            cut.resize(len, 0xff);
            assert_eq!(parse(&cut).is_some(), len >= 20, "{len}");
            for keep in [0usize, 4, 8, 24] {
                let mut bytes = cut.clone();
                for b in bytes.iter_mut().skip(keep) {
                    noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    *b = (noise >> 24) as u8;
                }
                let read = parse(&bytes);
                let mut store = Store::default();
                if let Some(n) = read {
                    store.apply(&n, None);
                }
            }
        }
        let mut foreign = good;
        foreign[0] ^= 1;
        assert_eq!(parse(&foreign), None);
    }

    #[test]
    fn the_list_follows_the_programs() {
        let mut s = Store::default();
        let add = Notify { tip: Some("One".into()), callback: Some(9), icon: Some(1), ..note(NIM_ADD, 10, 1) };
        assert_eq!(s.apply(&add, dot(1)), Change::Made(1));
        assert_eq!(s.apply(&Notify { tip: Some("Two".into()), ..note(NIM_ADD, 10, 2) }, None), Change::Made(2));
        let all = |s: &Store| s.list(|_| true).into_iter().map(|i| i.tip).collect::<Vec<_>>();
        assert_eq!(all(&s), ["One", "Two"]);
        let first = s.list(|_| true).remove(0);

        // Only what is given changes.
        assert_eq!(s.apply(&Notify { tip: Some("Uno".into()), ..note(NIM_MODIFY, 10, 1) }, None), Change::Changed);
        let e = s.get(&first.id).expect("same id");
        assert_eq!((e.shown.tip.as_str(), e.callback, e.shown.v), ("Uno", 9, first.v));
        assert_eq!(e.picture, dot(1));
        // A new address only for a new picture.
        let icon = Notify { icon: Some(2), ..note(NIM_MODIFY, 10, 1) };
        assert_eq!(s.apply(&icon, dot(1)), Change::Nothing);
        assert_eq!(s.apply(&icon, dot(2)), Change::Changed);
        assert_ne!(s.list(|_| true)[0].v, first.v);

        assert_eq!(s.apply(&Notify { hidden: Some(true), ..note(NIM_MODIFY, 10, 1) }, None), Change::Changed);
        assert_eq!(all(&s), ["Two"]);
        assert_eq!(s.apply(&Notify { hidden: Some(false), ..note(NIM_MODIFY, 10, 1) }, None), Change::Changed);
        // Added once more, as after a start of Explorer: same icon, same place, same version.
        assert_eq!(s.apply(&Notify { version: Some(4), ..note(NIM_SETVERSION, 10, 1) }, None), Change::Nothing);
        s.apply(&add, dot(2));
        assert_eq!((all(&s), s.icons[0].version), (vec!["One".into(), "Two".into()], 4));

        assert_eq!(s.apply(&note(NIM_MODIFY, 10, 3), None), Change::Unknown);
        assert_eq!(s.apply(&note(NIM_DELETE, 11, 1), None), Change::Nothing);
        assert_eq!(s.apply(&note(NIM_SETFOCUS, 10, 1), None), Change::Nothing);
        assert_eq!(s.apply(&note(NIM_DELETE, 10, 1), None), Change::Changed);
        assert_eq!(all(&s), ["Two"]);
        // Its program is gone.
        assert!(s.list(|_| false).is_empty());
        assert!(s.prune(|_| false) && !s.prune(|_| false) && s.icons.is_empty());
    }

    #[test]
    fn a_guid_names_the_icon_whatever_the_window() {
        let mut s = Store::default();
        let with = |message, hwnd, uid| Notify { guid: Some(GUID), ..note(message, hwnd, uid) };
        s.apply(&with(NIM_ADD, 10, 1), None);
        s.apply(&note(NIM_ADD, 10, 5), None);
        let id = s.list(|_| true)[0].id.clone();
        // The program started again.
        assert_eq!(s.apply(&with(NIM_ADD, 20, 3), None), Change::Changed);
        assert_eq!(s.icons.len(), 2);
        let e = s.get(&id).expect("same id");
        assert_eq!((e.hwnd, e.uid), (20, 3));
        // Only the GUID: everything else stays.
        let tip = Notify { tip: Some("New".into()), ..with(NIM_MODIFY, 0, 0) };
        assert_eq!(s.apply(&tip, None), Change::Changed);
        let e = s.get(&id).expect("same id");
        assert_eq!((e.hwnd, e.uid, e.shown.tip.as_str()), (20, 3, "New"));
        assert!(!s.prune(|hwnd| hwnd != 0));
        assert_eq!(s.apply(&with(NIM_DELETE, 0, 0), None), Change::Changed);
        // And nobody at all is no icon.
        assert_eq!(s.apply(&with(NIM_ADD, 0, 0), None), Change::Nothing);
        assert_eq!(s.icons.len(), 1);
        assert_eq!(s.icons[0].uid, 5);
    }

    #[test]
    fn a_second_add_becomes_a_change_without_balloon() {
        let add = full(NIM_ADD.0, ALL | NIF_INFO.0);
        let change = as_change(&add);
        assert_eq!(parse(&change), parse(&add).map(|n| Notify { message: NIM_MODIFY.0, ..n }));
        assert_eq!((change[20..24].to_vec(), &change[24..]), (ALL.to_le_bytes().to_vec(), &add[24..]));
        assert_eq!(as_change(&add[..20])[4..8], NIM_MODIFY.0.to_le_bytes());
    }

    #[test]
    fn no_fight_for_the_first_place() {
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        let look = |p: &mut Place, front, s| {
            let step = p.look(front, at(s));
            if step == Step::Raise {
                p.raised(at(s));
            }
            step
        };
        // Every raise is undone at once.
        let mut p = Place::default();
        let steps: Vec<_> = (0..4).map(|s| look(&mut p, Front::Other, s)).collect();
        assert_eq!(steps, [Step::Raise, Step::Raise, Step::Raise, Step::Rest]);
        assert!((4..63).all(|s| look(&mut p, Front::Other, s) == Step::Nothing));
        assert_eq!(look(&mut p, Front::Other, 63), Step::Raise);
        // Behind for a minute: put right after 10 s in front, and a break starts them again.
        assert!((64..73).all(|s| look(&mut p, Front::Us, s) == Step::Nothing));
        assert_eq!(look(&mut p, Front::Other, 73), Step::Raise);
        assert!((74..84).all(|s| look(&mut p, Front::Us, s) == Step::Nothing));
        assert_eq!(look(&mut p, Front::Us, 84), Step::Repair);
        assert!((85..99).all(|s| look(&mut p, Front::Us, s) == Step::Nothing));
        // Behind for long once more: only 10 minutes after the last time.
        assert!((100..102).all(|s| look(&mut p, Front::Other, s) == Step::Raise));
        assert_eq!(look(&mut p, Front::Other, 102), Step::Rest);
        assert_eq!(look(&mut p, Front::Us, 110), Step::Nothing);
        assert!((111..684).all(|s| look(&mut p, Front::Us, s) == Step::Nothing));
        assert_eq!(look(&mut p, Front::Us, 684), Step::Repair);
        // Not raised because somebody asks Explorer: not lost either.
        let mut p = Place::default();
        assert!((0..9).all(|s| p.look(Front::Other, at(s)) == Step::Raise));
        // Explorer is no rival, but once a second is enough.
        let mut p = Place::default();
        assert!((0..99).all(|s| look(&mut p, Front::Explorer, s) == Step::Raise));
        assert_eq!(p.look(Front::Explorer, at(98) + Duration::from_millis(900)), Step::Nothing);
    }

    /// One hour in steps of 0.2 s; we look once a second. `rival` says who is first after its turn.
    /// Raises, rests, broadcasts.
    fn hour(mut rival: impl FnMut(Instant, u64, Front) -> Front) -> [usize; 3] {
        let start = Instant::now();
        let (mut p, mut front, mut call) = (Place::default(), Front::Other, true);
        let mut count = [0; 3];
        for ms in (0..3_600_000).step_by(200) {
            let now = start + Duration::from_millis(ms);
            front = rival(now, ms, front);
            if ms % 1000 != 0 {
                continue;
            }
            match p.look(front, now) {
                Step::Nothing => {}
                Step::Raise => {
                    p.raised(now);
                    front = Front::Us;
                    count[0] += 1;
                }
                Step::Rest => count[1] += 1,
                Step::Repair => call = true,
            }
            if call && front == Front::Us {
                call = false;
                p.called(now);
                count[2] += 1;
            }
        }
        count
    }

    #[test]
    fn an_hour_with_a_rival_brings_few_broadcasts() {
        for every in [200, 1000, 3000, 4000, 8000, 15_000, 61_000, 75_000, 90_000, 700_000] {
            let [raises, rests, calls] = hour(|_, ms, front| if ms % every == 0 { Front::Other } else { front });
            println!("a rival every {every} ms: {raises} raises, {rests} rests, {calls} broadcasts");
            assert!((1..=6).contains(&calls), "{every}: {calls}");
            assert!(raises <= 460, "{every}: {raises}");
        }
        // Another Mac_into_pc, which looks half a second after us.
        let mut other = Place::default();
        let [raises, rests, calls] = hour(|now, ms, front| {
            let seen = if front == Front::Us { Front::Other } else { Front::Us };
            if ms % 1000 == 600 && other.look(seen, now) == Step::Raise {
                other.raised(now);
                return Front::Other;
            }
            front
        });
        println!("another Mac_into_pc: {raises} raises, {rests} rests, {calls} broadcasts");
        assert!((1..=6).contains(&calls), "{calls}");
        // Explorer: always taken back, never a rest, nothing missed.
        let count = hour(|_, ms, front| if ms % 4000 == 0 { Front::Explorer } else { front });
        assert_eq!(count, [900, 0, 1]);
    }

    #[test]
    fn clicks_in_the_words_of_each_version() {
        let old = |button| click_messages(0, 7, button, 100, 200);
        assert_eq!(old(Button::Left), [(7, 0x201), (7, 0x202)]);
        assert_eq!(old(Button::Right), [(7, 0x204), (7, 0x205)]);
        assert_eq!(old(Button::Double), [(7, 0x203), (7, 0x202)]);
        assert_eq!(click_messages(3, 7, Button::Left, 1, 2), [(7, 0x201), (7, 0x202), (7, 0x400)]);
        assert_eq!(click_messages(3, 7, Button::Right, 1, 2), [(7, 0x204), (7, 0x205), (7, 0x7b)]);
        let at = 0x00c8_0064;
        assert_eq!(click_messages(4, 7, Button::Left, 100, 200), [(at, 0x7_0201), (at, 0x7_0202), (at, 0x7_0400)]);
        assert_eq!(click_messages(4, 7, Button::Right, 100, 200), [(at, 0x7_0204), (at, 0x7_0205), (at, 0x7_007b)]);
        assert_eq!(click_messages(4, 7, Button::Double, 100, 200), [(at, 0x7_0203), (at, 0x7_0202)]);
        // Left of and above the main monitor, and an id with its highest bit set.
        assert_eq!(click_messages(4, 0x8001, Button::Double, -1, -2)[0], (0xfffe_ffff, 0x8001_0203));
    }

    #[test]
    fn pictures_get_smaller_without_dark_edges() {
        let small = Pixels { w: 2, h: 2, rgba: vec![9; 16] };
        assert_eq!(shrink(small.clone()), small);
        // Left half red, right half nothing.
        let line: Vec<u8> = (0..65).flat_map(|x| if x < 32 { [255, 0, 0, 255] } else { [0; 4] }).collect();
        let p = shrink(Pixels { w: 65, h: 65, rgba: line.repeat(65) });
        assert_eq!((p.w, p.h, p.rgba.len()), (32, 32, 32 * 32 * 4));
        assert_eq!(p.rgba[..4], [255, 0, 0, 255]);
        assert!(p.rgba.as_chunks::<4>().0.iter().all(|c| c[3] == 0 || c[..3] == [255, 0, 0]));
        // See-through, black, white.
        let (o, i) = ([0u8, 0, 0, 0], [255u8, 255, 255, 0]);
        let both = Pixels { w: 3, h: 2, rgba: [i, o, o, o, o, i].concat() };
        let p = black_and_white(both).expect("a picture");
        assert_eq!(p.rgba, [[0, 0, 0, 0], [0, 0, 0, 255], [255, 255, 255, 255]].concat());
    }

    #[test]
    fn system_icons_have_pixels() {
        let icon = unsafe { LoadIconW(None, IDI_APPLICATION) }.expect("an icon");
        let p = icon_pixels(icon).expect("pixels");
        assert_eq!((p.w.max(p.h), p.rgba.len()), (32, 32 * 32 * 4));
        assert!(p.rgba.as_chunks::<4>().0.iter().any(|c| c[3] == 255));
        assert_eq!(icon_pixels(HICON::default()), None);
    }

    // ---------------------------------------------------------------- with windows of our own classes: no program notices

    /// What a stand-in for Explorer got.
    #[derive(Debug, Clone, PartialEq)]
    enum Heard {
        /// dwData, wParam, bytes.
        Data(usize, usize, Vec<u8>),
        Posted(u32, usize, isize),
    }
    type Answer = Arc<dyn Fn(&Heard) -> isize + Send + Sync>;
    static ROLES: Mutex<Vec<(i64, Answer)>> = Mutex::new(Vec::new());

    unsafe extern "system" fn stand_in_proc(h: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        let role = ROLES.lock().expect("roles").iter().find(|r| r.0 == sys::raw(h)).map(|r| r.1.clone());
        let heard = match message {
            WM_COPYDATA => {
                let d = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
                let bytes = unsafe { std::slice::from_raw_parts(d.lpData.cast::<u8>(), d.cbData as usize) };
                Some(Heard::Data(d.dwData, wp.0, bytes.to_vec()))
            }
            WM_COMMAND | WM_SYSCOMMAND | WM_CLOSE | WM_USER.. => Some(Heard::Posted(message, wp.0, lp.0)),
            _ => None,
        };
        match (role, heard) {
            (Some(role), Some(heard)) => LRESULT(role(&heard)),
            _ => unsafe { DefWindowProcW(h, message, wp, lp) },
        }
    }

    /// A window with a thread that answers as told, and what it heard.
    struct StandIn {
        window: i64,
        heard: Arc<Mutex<Vec<Heard>>>,
        stop: pump::Stop,
    }
    impl StandIn {
        fn new(class: PCWSTR, answer: impl Fn(&Heard) -> isize + Send + Sync + 'static) -> StandIn {
            struct Name(PCWSTR);
            // SAFETY: a literal.
            unsafe impl Send for Name {}
            let heard = Arc::new(Mutex::new(Vec::new()));
            let log = heard.clone();
            let role: Answer = Arc::new(move |h| {
                log.lock().expect("log").push(h.clone());
                answer(h)
            });
            let (tx, rx) = mpsc::channel();
            let name = Name(class);
            let stop = pump::spawn("stand-in", move || {
                let name = name;
                let window = own_window(name.0);
                ROLES.lock().expect("roles").push((sys::raw(window.0), role));
                let _ = tx.send(sys::raw(window.0));
                Ok(window)
            });
            StandIn { window: rx.recv().expect("window"), heard, stop: stop.expect("thread") }
        }
        /// The tray messages and flags it heard since the last look.
        fn calls(&self) -> Vec<(u32, u32)> {
            let number = |b: &[u8], at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
            let heard = std::mem::take(&mut *self.heard.lock().expect("log"));
            let data = heard.iter().filter_map(|h| if let Heard::Data(1, _, b) = h { Some(b) } else { None });
            data.map(|b| (number(b, 4), number(b, 20))).collect()
        }
    }

    /// The message of a tray call, if it is one.
    fn call_of(h: &Heard) -> Option<NOTIFY_ICON_MESSAGE> {
        let Heard::Data(1, _, bytes) = h else { return None };
        parse(bytes).map(|n| NOTIFY_ICON_MESSAGE(n.message))
    }

    fn tray_with(class: PCWSTR, target: &StandIn) -> (Tray, HWND) {
        let tray = launch(Plan { class, broadcast: false, stand_in: Some(target.window) }, || {}).expect("starts");
        (tray, find(class).expect("our window"))
    }

    /// A call from the window `from`, with a tip and a callback.
    fn call(message: NOTIFY_ICON_MESSAGE, from: HWND, more: u32) -> Vec<u8> {
        let mut data = full(message.0, NIF_TIP.0 | NIF_MESSAGE.0 | more);
        data[12..16].copy_from_slice(&(sys::raw(from) as u32).to_le_bytes());
        data
    }

    struct OwnWindow(HWND);
    impl Drop for OwnWindow {
        fn drop(&mut self) {
            let _ = unsafe { DestroyWindow(self.0) };
        }
    }

    /// Seen by nobody: a message-only window.
    fn own_window(class: PCWSTR) -> OwnWindow {
        unsafe {
            let instance = GetModuleHandleW(None).expect("module").into();
            let c = WNDCLASSW { lpfnWndProc: Some(stand_in_proc), hInstance: instance, lpszClassName: class, ..Default::default() };
            RegisterClassW(&c);
            let made = CreateWindowExW(Default::default(), class, None, WS_POPUP, 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(instance), None);
            OwnWindow(made.expect("window"))
        }
    }

    fn find(class: PCWSTR) -> Option<HWND> {
        unsafe { FindWindowW(class, None) }.ok()
    }

    fn send(to: HWND, kind: usize, bytes: &[u8]) -> isize {
        let d = COPYDATASTRUCT { dwData: kind, cbData: bytes.len() as u32, lpData: bytes.as_ptr() as *mut _ };
        unsafe { SendMessageW(to, WM_COPYDATA, Some(WPARAM(77)), Some(LPARAM(&raw const d as isize))) }.0
    }

    #[test]
    fn everything_is_passed_on_unchanged() {
        let class = w!("MacIntoPcTrayTestPass");
        let target = StandIn::new(w!("MacIntoPcTrayTestPassTarget"), |h| match h {
            Heard::Data(kind, ..) => 40 + *kind as isize,
            Heard::Posted(..) => 0,
        });
        let changes = Arc::new(AtomicUsize::new(0));
        let count = changes.clone();
        let plan = Plan { class, broadcast: false, stand_in: Some(target.window) };
        let tray = launch(plan, move || {
            count.fetch_add(1, Ordering::SeqCst);
        })
        .expect("starts");
        let host = find(class).expect("our window");
        assert_eq!(lost(host), Some(0));

        let me = own_window(w!("MacIntoPcTrayTestPassSender"));
        let add = call(NIM_ADD, me.0, 0);
        let messages: [(usize, &[u8]); 4] = [(1, &add), (0, b"app bar"), (3, b"where"), (99, b"who knows")];
        for (kind, bytes) in messages {
            assert_eq!(send(host, kind, bytes), 40 + kind as isize);
        }
        let sent = messages.map(|(kind, bytes)| Heard::Data(kind, 77, bytes.to_vec()));
        assert_eq!(*target.heard.lock().expect("log"), sent);
        let list = tray.list();
        assert_eq!((list.len(), list[0].tip.as_str(), changes.load(Ordering::SeqCst)), (1, "Volume: 40%", 1));
        assert!(list[0].exe.to_lowercase().ends_with(".exe"));
        assert_eq!(tray.click("nobody", Button::Left, 0, 0), Err(GONE.into()));
        // Nobody closes it from outside.
        unsafe { SendMessageW(host, WM_CLOSE, None, None) };
        assert!(sys::is_window(host));

        // Explorer is gone: programs still get a yes for their icons, and nobody else does.
        (target.stop)();
        let say = |message| send(host, 1, &call(message, me.0, 0));
        assert_eq!((say(NIM_ADD), say(NIM_SETVERSION), say(NIM_MODIFY)), (1, 1, 1));
        assert_eq!(lock(&tray.store).icons[0].version, 4);
        assert_eq!((say(NIM_SETFOCUS), say(NIM_DELETE)), (0, 1));
        assert_eq!((say(NIM_MODIFY), say(NIM_SETVERSION)), (0, 0), "never added");
        assert_eq!((send(host, 0, b"app bar"), send(host, 3, b"where")), (0, 0));
        assert_eq!(lost(host), Some(1));
        assert!(tray.list().is_empty());

        // The program ends without a word.
        send(host, 1, &add);
        assert_eq!(tray.list().len(), 1);
        let id = tray.list()[0].id.clone();
        drop(me);
        assert!(tray.list().is_empty());
        assert_eq!(tray.click(&id, Button::Left, 0, 0), Err(GONE.into()));
        let end = Instant::now() + Duration::from_secs(4);
        while tray.picture(&id).is_some() || !lock(&tray.store).icons.is_empty() {
            assert!(Instant::now() < end, "the timer takes it out");
            thread::sleep(Duration::from_millis(50));
        }
        drop(tray);
        assert_eq!(find(class), None);
    }

    #[test]
    fn an_icon_that_explorer_still_has_is_added_with_a_yes() {
        // As Explorer after our broadcast.
        let target = StandIn::new(w!("MacIntoPcTrayTestHasTarget"), |h| isize::from(call_of(h) != Some(NIM_ADD)));
        let (tray, host) = tray_with(w!("MacIntoPcTrayTestHas"), &target);
        let me = own_window(w!("MacIntoPcTrayTestHasSender"));
        assert_eq!(send(host, 1, &call(NIM_ADD, me.0, NIF_INFO.0)), 1);
        let flags = NIF_TIP.0 | NIF_MESSAGE.0;
        assert_eq!(target.calls(), [(NIM_ADD.0, flags | NIF_INFO.0), (NIM_MODIFY.0, flags)]);
        assert_eq!(send(host, 1, &call(NIM_SETVERSION, me.0, 0)), 1);
        let store = lock(&tray.store);
        assert_eq!((store.icons.len(), store.icons[0].version), (1, 4));
    }

    #[test]
    fn a_refused_icon_is_not_listed() {
        let says = Arc::new(AtomicUsize::new(0));
        let answer = says.clone();
        let target = StandIn::new(w!("MacIntoPcTrayTestNoTarget"), move |_| answer.load(Ordering::SeqCst) as isize);
        let class = w!("MacIntoPcTrayTestNo");
        let told = Arc::new(AtomicUsize::new(0));
        let count = told.clone();
        let plan = Plan { class, broadcast: false, stand_in: Some(target.window) };
        let tray = launch(plan, move || {
            count.fetch_add(1, Ordering::SeqCst);
        })
        .expect("starts");
        let host = find(class).expect("our window");
        let me = own_window(w!("MacIntoPcTrayTestNoSender"));
        assert_eq!(send(host, 1, &call(NIM_ADD, me.0, 0)), 0);
        assert_eq!((tray.list().len(), told.load(Ordering::SeqCst)), (0, 0));
        // One that was there before stays.
        says.store(1, Ordering::SeqCst);
        assert_eq!(send(host, 1, &call(NIM_ADD, me.0, 0)), 1);
        says.store(0, Ordering::SeqCst);
        assert_eq!(send(host, 1, &call(NIM_ADD, me.0, 0)), 0);
        assert_eq!((tray.list().len(), told.load(Ordering::SeqCst)), (1, 1));
    }

    #[test]
    fn two_changes_at_once_make_one_icon() {
        let target = StandIn::new(w!("MacIntoPcTrayTestSlowTarget"), |_| {
            thread::sleep(Duration::from_millis(200));
            1
        });
        let (tray, host) = tray_with(w!("MacIntoPcTrayTestSlow"), &target);
        let me = own_window(w!("MacIntoPcTrayTestSlowSender"));
        // The second comes while Explorer is still busy with the first, and waits for its turn.
        let both = |second: NOTIFY_ICON_MESSAGE| {
            let (host, me) = (sys::raw(host), sys::raw(me.0));
            let say = move |message| send(sys::hwnd(host), 1, &call(message, sys::hwnd(me), 0));
            let first = thread::spawn(move || say(NIM_MODIFY));
            thread::sleep(Duration::from_millis(60));
            assert_eq!((say(second), first.join().expect("sender")), (1, 1));
        };
        both(NIM_MODIFY);
        assert_eq!(lock(&tray.store).icons.len(), 1);
        send(host, 1, &call(NIM_DELETE, me.0, 0));
        assert!(lock(&tray.store).icons.is_empty());
        // Deleted while Explorer is busy with a change.
        both(NIM_DELETE);
        assert!(lock(&tray.store).icons.is_empty());
    }

    #[test]
    fn sixty_programs_at_once_are_all_heard() {
        let target = StandIn::new(w!("MacIntoPcTrayTestCrowdTarget"), |_| {
            thread::sleep(Duration::from_millis(5));
            1
        });
        let (tray, host) = tray_with(w!("MacIntoPcTrayTestCrowd"), &target);
        let me = own_window(w!("MacIntoPcTrayTestCrowdSender"));
        let go = Arc::new(std::sync::Barrier::new(60));
        let senders: Vec<_> = (1..=60u32)
            .map(|uid| {
                let (go, host) = (go.clone(), sys::raw(host));
                let mut add = call(NIM_ADD, me.0, 0);
                add[16..20].copy_from_slice(&uid.to_le_bytes());
                thread::spawn(move || {
                    go.wait();
                    send(sys::hwnd(host), 1, &add)
                })
            })
            .collect();
        let yes = senders.into_iter().map(|s| s.join().expect("sender")).filter(|&a| a == 1).count();
        assert_eq!((yes, target.calls().len(), tray.list().len()), (60, 60, 60));
    }

    #[test]
    fn commands_and_private_messages_go_to_explorer() {
        let target = StandIn::new(w!("MacIntoPcTrayTestPostTarget"), |_| 0);
        let (_tray, host) = tray_with(w!("MacIntoPcTrayTestPost"), &target);
        let registered = unsafe { RegisterWindowMessageW(w!("MacIntoPcTrayTestMessage")) };
        let created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        let messages = [
            (WM_COMMAND, 419, 0), (WM_SYSCOMMAND, SC_TASKLIST as usize, -1), (WM_USER, 1, 2), (WM_USER + 372, 3, 4),
            (WM_APP + 5, 5, 6), (0xbfff, 7, -8),
        ];
        // Only for us, or for nobody.
        let kept = [(created, 0, 0), (registered, 7, -8), (WM_CLOSE, 0, 0), (WM_SYSCOMMAND, SC_CLOSE as usize | 1, 0)];
        for (message, wp, lp) in kept.into_iter().chain(messages) {
            assert_eq!(unsafe { SendMessageW(host, message, Some(WPARAM(wp)), Some(LPARAM(lp))) }.0, 0);
        }
        let end = Instant::now() + Duration::from_secs(4);
        while target.heard.lock().expect("log").len() < messages.len() && Instant::now() < end {
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(*target.heard.lock().expect("log"), messages.map(|(m, wp, lp)| Heard::Posted(m, wp, lp)));
        assert!(sys::is_window(host));
    }

    #[test]
    fn what_was_deleted_behind_our_back_is_taken_out() {
        // It has no icons 7 and 9, but the one with the GUID. 9 is added again before it answers.
        let store = Shared::default();
        let theirs = store.clone();
        let target = StandIn::new(w!("MacIntoPcTrayTestCheckTarget"), move |h| {
            let Heard::Data(1, _, bytes) = h else { return 0 };
            let n = parse(bytes).expect("tray data");
            if n.uid == 9 {
                lock(&theirs).apply(&note(NIM_ADD, 10, 9), None);
            }
            isize::from(n.guid == Some(GUID))
        });
        let host = Host {
            window: HWND::default(),
            plan: Plan { class: w!("MacIntoPcTrayTestCheck"), broadcast: false, stand_in: Some(target.window) },
            created: 0,
            explorer: Cell::default(),
            lost: Cell::default(),
            call: Cell::default(),
            place: RefCell::default(),
            said: Cell::default(),
            store: store.clone(),
            on_change: Box::new(|| {}),
        };
        lock(&store).apply(&note(NIM_ADD, 10, 7), None);
        lock(&store).apply(&Notify { guid: Some(GUID), ..note(NIM_ADD, 10, 8) }, None);
        lock(&store).apply(&note(NIM_ADD, 10, 9), None);
        let uids = || lock(&store).icons.iter().map(|e| e.uid).collect::<Vec<_>>();
        host.check();
        assert_eq!(target.calls(), [(NIM_MODIFY.0, 0), (NIM_MODIFY.0, NIF_GUID.0), (NIM_MODIFY.0, 0)]);
        assert_eq!(uids(), [8, 9]);
        // Not one yes: nothing is taken out.
        lock(&store).apply(&Notify { guid: Some(GUID), ..note(NIM_DELETE, 10, 8) }, None);
        lock(&store).apply(&note(NIM_ADD, 10, 7), None);
        host.check();
        assert_eq!(uids(), [9, 7]);
        // No answer is not a no.
        (target.stop)();
        host.check();
        assert_eq!(uids(), [9, 7]);
    }

    #[test]
    fn a_target_that_hangs_does_not_hold_us() {
        let class = w!("MacIntoPcTrayTestHang");
        let (tx, rx) = mpsc::channel();
        let (wake, sleep) = mpsc::channel::<()>();
        let hung = thread::spawn(move || {
            let window = own_window(w!("MacIntoPcTrayTestHangTarget"));
            let _ = tx.send(sys::raw(window.0));
            let _ = sleep.recv(); // looks at no message
        });
        let target = rx.recv().expect("window");
        let tray = launch(Plan { class, broadcast: false, stand_in: Some(target) }, || {}).expect("starts");
        let host = sys::raw(find(class).expect("our window"));
        let begin = Instant::now();
        let sender = thread::spawn(move || (send(sys::hwnd(host), 0, b"app bar"), begin.elapsed()));
        thread::sleep(Duration::from_millis(100)); // now it waits for the target
        let begin = Instant::now();
        drop(tray);
        assert!(begin.elapsed() < Duration::from_secs(2), "{:?}", begin.elapsed());
        let (answer, took) = sender.join().expect("sender");
        assert!(answer == 0 && took < Duration::from_secs(4), "{answer} {took:?}");
        let end = Instant::now() + Duration::from_secs(2);
        while find(class).is_some() {
            assert!(Instant::now() < end, "the window goes when the wait is over");
            thread::sleep(Duration::from_millis(20));
        }
        let _ = wake.send(());
        let _ = hung.join();
    }

    // ---------------------------------------------------------------- with the real Explorer, only when asked for

    fn taskbar_place() -> Option<(usize, RECT)> {
        ask_explorer(ABM_GETTASKBARPOS, APPBARDATA::default()).map(|(answer, d)| (answer, d.rc))
    }

    /// Where a bar at the top may go. A question only: nothing is reserved.
    fn proposal(window: HWND) -> Option<(usize, u32, RECT)> {
        let rc = RECT { left: 10, top: -20, right: 700, bottom: 30 };
        let data = APPBARDATA { hWnd: window, uEdge: ABE_TOP, rc, ..Default::default() };
        ask_explorer(ABM_QUERYPOS, data).map(|(answer, d)| (answer, d.uEdge, d.rc))
    }

    /// Started by tray_live in a second process. Only asks where the taskbar is.
    #[test]
    #[ignore]
    fn place_from_another_process() {
        println!("place {:?}", taskbar_place());
    }

    fn trays_of_this_process() -> usize {
        let (mut last, mut count) = (None, 0);
        for _ in 0..32 {
            let Ok(h) = (unsafe { FindWindowExW(None, last, TRAY_CLASS, None) }) else { break };
            count += usize::from(sys::is_ours(sys::window_ids(h).0));
            last = Some(h);
        }
        count
    }

    /// Two small icons for a moment. No broadcast.
    #[test]
    #[ignore]
    fn tray_live() {
        let explorer = explorer_tray().expect("Explorer runs");
        let state = ask_explorer(ABM_GETSTATE, APPBARDATA::default()).expect("a state").0;
        let place = taskbar_place().expect("a place");
        let me = own_window(w!("MacIntoPcTrayLive"));
        let proposed = proposal(me.0).expect("a proposal");
        println!("proposal: {proposed:?}");
        let changes = Arc::new(AtomicUsize::new(0));
        let count = changes.clone();
        let tray = launch(Plan { class: TRAY_CLASS, broadcast: false, stand_in: None }, move || {
            count.fetch_add(1, Ordering::SeqCst);
        })
        .expect("starts");

        // We are first, Explorer's is still found, and app bar questions get the same answers through us.
        let first = first_tray();
        assert!(sys::is_ours(sys::window_ids(first).0));
        assert_eq!(explorer_tray(), Some(explorer));
        assert_eq!(ask_explorer(ABM_GETSTATE, APPBARDATA::default()).map(|a| a.0), Some(state));
        assert_eq!(taskbar_place(), Some(place));
        assert_eq!(proposal(me.0), Some(proposed));
        let other = std::process::Command::new(std::env::current_exe().expect("exe"))
            .args(["--ignored", "--exact", "--nocapture", "tray::tests::place_from_another_process"])
            .output()
            .expect("runs");
        let said = String::from_utf8_lossy(&other.stdout).into_owned();
        assert!(said.contains(&format!("place {:?}", Some(place))), "{said}");
        assert_eq!(lost(first), Some(0));
        let band = unsafe { (GetPropW(explorer, TASKBAND), GetPropW(first, TASKBAND)) };
        println!("task band: {band:?}");
        assert_eq!(band.0, band.1);

        let icon = unsafe { LoadIconW(None, IDI_APPLICATION) }.expect("an icon");
        let data = |uid: u32| {
            let mut d = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: me.0,
                uID: uid,
                uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                uCallbackMessage: WM_APP + uid,
                hIcon: icon,
                ..Default::default()
            };
            for (to, from) in d.szTip.iter_mut().zip("Mac_into_pc test".encode_utf16()) {
                *to = from;
            }
            d
        };
        let call = |what: NOTIFY_ICON_MESSAGE, uid: u32| {
            let mut d = data(uid);
            d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            unsafe { Shell_NotifyIconW(what, &d) }.as_bool()
        };
        assert!(call(NIM_ADD, 1) && call(NIM_ADD, 2), "Explorer said yes");
        let mine = |tray: &Tray| tray.list().into_iter().filter(|i| i.tip == "Mac_into_pc test").collect::<Vec<_>>();
        let list = mine(&tray);
        assert_eq!(list.len(), 2);
        assert!(list[0].exe.eq_ignore_ascii_case(&std::env::current_exe().expect("exe").to_string_lossy()));
        assert_eq!(tray.picture(&list[0].id).map(|p| (p.w, p.h)), Some((32, 32)));
        assert!(changes.load(Ordering::SeqCst) >= 2);
        let who = NOTIFYICONIDENTIFIER {
            cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32, hWnd: me.0, uID: 1, ..Default::default()
        };
        println!("where Explorer shows it: {:?}", unsafe { Shell_NotifyIconGetRect(&who) });

        let clicks = |uid: u32| {
            let (mut got, mut msg) = (Vec::new(), MSG::default());
            let end = Instant::now() + Duration::from_millis(300);
            while Instant::now() < end {
                while unsafe { PeekMessageW(&mut msg, Some(me.0), 0, 0, PM_REMOVE) }.as_bool() {
                    if msg.message == WM_APP + uid {
                        got.push((msg.wParam.0, msg.lParam.0));
                    }
                    unsafe { DispatchMessageW(&msg) };
                }
                thread::sleep(Duration::from_millis(5));
            }
            got
        };
        clicks(1);
        tray.click(&list[0].id, Button::Left, 30, 40).expect("a click");
        assert_eq!(clicks(1), click_messages(0, 1, Button::Left, 30, 40));
        assert!(call(NIM_SETVERSION, 2));
        tray.click(&list[1].id, Button::Right, 30, 40).expect("a click");
        assert_eq!(clicks(2), click_messages(4, 2, Button::Right, 30, 40));

        assert!(call(NIM_DELETE, 1));
        assert_eq!(mine(&tray).len(), 1);
        let begin = Instant::now();
        drop(tray);
        assert!(begin.elapsed() < Duration::from_secs(1));
        assert_eq!(trays_of_this_process(), 0);
        // Explorer had them all along: the deleted one is gone, the other one answers.
        assert_eq!(first_tray(), explorer);
        assert_eq!(taskbar_place(), Some(place));
        assert!(!call(NIM_MODIFY, 1) && call(NIM_MODIFY, 2) && call(NIM_DELETE, 2));
    }
}
