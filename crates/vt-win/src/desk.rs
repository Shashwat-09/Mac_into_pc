//! Puts a window of ours between the wallpaper and the desktop icons, and tells what the PC around it is doing.
//!
//! Since Windows 11 24H2 the desktop is one window, Progman, without a surface of its own. In it lie, from the top: the icons
//! (SHELLDLL_DefView) and the wallpaper (a WorkerW, once asked for). Ours goes between the two. Before 24H2 the wallpaper was a
//! WorkerW of its own under the one with the icons, and ours goes into it. A desktop that looks like neither is left alone.
use crate::{pump, sys, Rect};
use std::cell::{Cell, RefCell};
use std::io::Write;
use std::time::{Duration, Instant};
use windows::core::{w, BOOL, GUID, HRESULT, PCWSTR};
use windows::Win32::Foundation::{COLORREF, ERROR_INVALID_PARAMETER, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{RedrawWindow, ScreenToClient, RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{
    GetSystemPowerStatus, RegisterPowerSettingNotification, UnregisterPowerSettingNotification, HPOWERNOTIFY,
    POWERBROADCAST_SETTING, SYSTEM_POWER_STATUS,
};
use windows::Win32::System::RemoteDesktop::{WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION};
use windows::Win32::System::Threading::AttachThreadInput;
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

// ---------------------------------------------------------------- the rules, without Windows

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Icons,
    Worker,
    Other,
}

/// The desktop as Windows built it. Both lists from the top to the bottom.
#[derive(Debug, Clone, PartialEq, Default)]
struct Tree {
    /// 0 while Explorer is away.
    progman: i64,
    /// 24H2 and later: Progman has no surface of its own.
    raised: bool,
    inside: Vec<(i64, Kind)>,
    /// Visible WorkerW windows of Explorer that stand on their own, and whether the icons are in them.
    workers: Vec<(i64, bool)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Plan {
    /// Into `parent`, right under `icons`, above `picture`.
    Between { parent: i64, icons: i64, picture: i64 },
    /// Into the window that shows the wallpaper.
    Inside { parent: i64 },
    /// Windows has not split the desktop yet: ask it to.
    Ask,
    Unknown,
}

fn plan(t: &Tree) -> Plan {
    if t.progman == 0 {
        return Plan::Unknown;
    }
    let icons = t.inside.iter().position(|n| n.1 == Kind::Icons);
    if t.raised {
        let Some(i) = icons else { return Plan::Unknown };
        return match t.inside[i + 1..].iter().find(|n| n.1 == Kind::Worker) {
            Some(picture) => Plan::Between { parent: t.progman, icons: t.inside[i].0, picture: picture.0 },
            None => Plan::Ask,
        };
    }
    match t.workers.iter().position(|w| w.1) {
        Some(i) => t.workers.get(i + 1).map_or(Plan::Ask, |w| Plan::Inside { parent: w.0 }),
        None if icons.is_some() => Plan::Ask,
        None => Plan::Unknown,
    }
}

/// `parent`: of our window now.
fn lies_right(t: &Tree, ours: i64, parent: i64) -> bool {
    let at = |h: i64| t.inside.iter().position(|n| n.0 == h);
    match plan(t) {
        Plan::Between { parent: p, icons, picture } => parent == p && at(icons) < at(ours) && at(ours) < at(picture),
        Plan::Inside { parent: p } => parent == p,
        Plan::Ask | Plan::Unknown => false,
    }
}

// ---------------------------------------------------------------- reading the desktop

fn children(parent: Option<HWND>, class: PCWSTR) -> Vec<HWND> {
    let mut out: Vec<HWND> = Vec::new();
    // Windows may change the list while we walk along it: never more than this many steps.
    while out.len() < 200 {
        match unsafe { FindWindowExW(parent, out.last().copied(), class, None) } {
            Ok(h) if !h.is_invalid() && !out.contains(&h) => out.push(h),
            _ => break,
        }
    }
    out
}

fn read() -> Tree {
    let Ok(progman) = (unsafe { FindWindowW(w!("Progman"), None) }) else { return Tree::default() };
    let (pid, _) = sys::window_ids(progman);
    let kind = |h: HWND| match sys::class_name(h).as_str() {
        "SHELLDLL_DefView" => Kind::Icons,
        "WorkerW" => Kind::Worker,
        _ => Kind::Other,
    };
    Tree {
        progman: sys::raw(progman),
        raised: unsafe { GetWindowLongPtrW(progman, GWL_EXSTYLE) } as u32 & WS_EX_NOREDIRECTIONBITMAP.0 != 0,
        inside: children(Some(progman), PCWSTR::null()).into_iter().map(|h| (sys::raw(h), kind(h))).collect(),
        workers: children(None, w!("WorkerW"))
            .into_iter()
            .filter(|&h| sys::window_ids(h).0 == pid && unsafe { IsWindowVisible(h) }.as_bool())
            .map(|h| (sys::raw(h), !children(Some(h), w!("SHELLDLL_DefView")).is_empty()))
            .collect(),
    }
}

/// The desktop as text, for the trial program.
pub fn describe() -> String {
    let t = read();
    let place = |h: i64| {
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(sys::hwnd(h), &mut r) };
        let shown = unsafe { IsWindowVisible(sys::hwnd(h)) }.as_bool();
        let (w, h2) = (r.right - r.left, r.bottom - r.top);
        format!("{h:#x} {} at {},{} size {w}x{h2}{}", sys::class_name(sys::hwnd(h)), r.left, r.top, if shown { "" } else { " hidden" })
    };
    let mut out = format!("{} raised={}\n", place(t.progman), t.raised);
    for (h, kind) in &t.inside {
        out += &format!("    {} {kind:?}\n", place(*h));
    }
    for (h, icons) in &t.workers {
        out += &format!("{} icons={icons}\n", place(*h));
        for c in children(Some(sys::hwnd(*h)), PCWSTR::null()) {
            out += &format!("    {}\n", place(sys::raw(c)));
        }
    }
    out + &format!("plan: {:?}", plan(&t))
}

/// The plan once Windows has split the desktop; asks for that when needed. Explorer does the same itself when its wallpaper
/// changes, so nothing has to be put back.
fn split() -> Plan {
    let mut now = plan(&read());
    for (wp, lp) in [(0xD, 1), (0, 0)] {
        if now != Plan::Ask {
            return now;
        }
        let progman = sys::hwnd(read().progman);
        unsafe { SendMessageTimeoutW(progman, 0x052C, WPARAM(wp), LPARAM(lp), SMTO_ABORTIFHUNG, 1000, None) };
        let until = Instant::now() + Duration::from_millis(500);
        loop {
            now = plan(&read());
            if now != Plan::Ask || Instant::now() > until {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
    now
}

// ---------------------------------------------------------------- our window

fn parent_of(h: HWND) -> i64 {
    sys::raw(unsafe { GetAncestor(h, GA_PARENT) })
}

/// The edge, title and popup styles a window of its own may have.
const LOOSE: u32 = WS_POPUP.0 | WS_CAPTION.0 | WS_THICKFRAME.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0;
/// Layered: Progman has no surface that a plain child could draw on. No parent notify: nothing of ours is ever sent to Explorer.
const EXTRA: u32 = WS_EX_LAYERED.0 | WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOPARENTNOTIFY.0;

fn style(h: HWND, which: WINDOW_LONG_PTR_INDEX, off: u32, on: u32) {
    unsafe { SetWindowLongPtrW(h, which, ((GetWindowLongPtrW(h, which) as u32 & !off) | on) as i32 as isize) };
}

/// True when it is there: behind the icons, as large as the primary monitor, and shown. `hwnd` is one of our own windows; it must
/// be put back with `take_out` before it is destroyed. False: the window is hidden and the desktop is as it was.
/// Waits for Explorer, a few seconds when that hangs: never on the thread of a window. May be called again at any time.
pub fn put_behind_icons(hwnd: i64) -> bool {
    let h = sys::hwnd(hwnd);
    if !sys::is_window(h) || !sys::is_ours(sys::window_ids(h).0) {
        return false;
    }
    let _px = sys::PhysicalPixels::enter();
    let done = attach(h).is_some() && still_there(hwnd);
    if !done {
        take_out(hwnd);
    }
    done
}

fn attach(h: HWND) -> Option<()> {
    let (parent, below) = match split() {
        Plan::Between { parent, icons, .. } => (sys::hwnd(parent), sys::hwnd(icons)),
        Plan::Inside { parent } => (sys::hwnd(parent), HWND_TOP),
        Plan::Ask | Plan::Unknown => return None,
    };
    unsafe {
        // A hung Explorer would hold us inside SetParent for ever.
        if SendMessageTimeoutW(parent, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, None).0 == 0 {
            return None;
        }
        if parent_of(h) != sys::raw(parent) {
            let _ = ShowWindow(h, SW_HIDE);
            lay_into(h, parent)?;
        }
        // Without this a hung Explorer would freeze every window of ours: better no wallpaper than that.
        if let Err(e) = keep_apart(sys::raw(h)) {
            let _ = writeln!(std::io::stderr(), "mac_into_pc: the wallpaper stays away, Windows does not part it from Explorer: {e}");
            return None;
        }
        SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA).ok()?;
        let m = screen()?;
        let mut at = POINT { x: m.x, y: m.y };
        ScreenToClient(parent, &mut at).ok().ok()?;
        SetWindowPos(h, Some(below), at.x, at.y, m.w, m.h, SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW).ok()
    }
}

/// A child of `parent`, which belongs to another thread, that takes neither mouse nor focus: a disabled window gets no clicks,
/// nor do the windows of the page inside it, and so nothing gives them the focus.
fn lay_into(h: HWND, parent: HWND) -> Option<()> {
    let _ = unsafe { EnableWindow(h, false) };
    style(h, GWL_STYLE, LOOSE, WS_CHILD.0);
    style(h, GWL_EXSTYLE, WS_EX_APPWINDOW.0, EXTRA);
    unsafe { SetParent(h, Some(parent)) }.ok().map(|_| ())
}

/// A window in one of another thread shares the keyboard and focus of that thread: then every change of focus between our own
/// windows waits for Explorer. SetParent joins the two, this parts them again. True when they were joined. Cheap, so it is also
/// asked from time to time: whatever joined them again does not last.
pub fn keep_apart(hwnd: i64) -> Result<bool, String> {
    let h = sys::hwnd(hwnd);
    let ((_, ours), (_, theirs)) = (sys::window_ids(h), sys::window_ids(sys::hwnd(parent_of(h))));
    let mut joined = false;
    // Windows counts how often they were joined.
    for _ in 0..16 {
        match unsafe { AttachThreadInput(ours, theirs, false) }.ok() {
            Ok(()) => joined = true,
            Err(e) if e.code() == HRESULT::from_win32(ERROR_INVALID_PARAMETER.0) => return Ok(joined), // nothing left to part
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("they are joined again and again".into())
}

fn screen() -> Option<Rect> {
    let (m, _) = sys::monitor_rects(sys::primary())?;
    Some(Rect { x: m.left, y: m.top, w: m.right - m.left, h: m.bottom - m.top })
}

/// Off the desktop: hidden, and a window of its own again. The wallpaper of Windows shows.
pub fn take_out(hwnd: i64) {
    let h = sys::hwnd(hwnd);
    if !sys::is_window(h) || !sys::is_ours(sys::window_ids(h).0) {
        return;
    }
    unsafe {
        let _ = ShowWindow(h, SW_HIDE);
        if GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_CHILD.0 == 0 {
            return;
        }
        let parent = GetAncestor(h, GA_PARENT);
        let _ = SetParent(h, None);
        style(h, GWL_STYLE, WS_CHILD.0 | WS_VISIBLE.0, WS_POPUP.0);
        let _ = EnableWindow(h, true);
        // On older builds our last picture would stay in the window that shows the wallpaper.
        let _ = RedrawWindow(Some(parent), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
    }
}

/// Explorer restarted or changed its windows, or the screen has another size: false when the window no longer lies behind the
/// icons over the whole primary monitor.
pub fn still_there(hwnd: i64) -> bool {
    let h = sys::hwnd(hwnd);
    if !sys::is_window(h) || !unsafe { IsWindowVisible(h) }.as_bool() {
        return false;
    }
    let _px = sys::PhysicalPixels::enter();
    let mut r = RECT::default();
    let whole = unsafe { GetWindowRect(h, &mut r) }.is_ok()
        && screen() == Some(Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top });
    whole && lies_right(&read(), hwnd, parent_of(h))
}

/// Hides it without waiting for anybody: for the moment Mac_into_pc closes, when the thread of the window may be busy.
pub fn hide_soon(hwnd: i64) {
    let h = sys::hwnd(hwnd);
    if !sys::is_window(h) || !sys::is_ours(sys::window_ids(h).0) {
        return;
    }
    let _ = unsafe { ShowWindowAsync(h, SW_HIDE) };
    // Before 24H2 our last picture would stay in the window that shows the wallpaper. Only marked: Explorer paints when it likes.
    let parent = unsafe { GetAncestor(h, GA_PARENT) };
    if sys::class_name(parent) == "WorkerW" {
        let _ = unsafe { RedrawWindow(Some(parent), None, None, RDW_INVALIDATE | RDW_ERASE) };
    }
}

// ---------------------------------------------------------------- what the PC is doing

/// Do these windows together lie over `area`? Looked at in the middle of each field of a coarse grid.
fn covers(area: Rect, windows: &[Rect]) -> bool {
    const FIELDS: (i32, i32) = (24, 14);
    let hidden = |x: i32, y: i32| windows.iter().any(|r| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h);
    let at = |from: i32, size: i32, i: i32, n: i32| from + (size as i64 * (2 * i + 1) as i64 / (2 * n) as i64) as i32;
    area.w > 0 && area.h > 0
        && (0..FIELDS.1).all(|j| (0..FIELDS.0).all(|i| hidden(at(area.x, area.w, i, FIELDS.0), at(area.y, area.h, j, FIELDS.1))))
}

/// Something one looks at, and not through: no overlays, tool windows, bars, and not the desktop itself.
fn solid(h: HWND) -> bool {
    let (ex, st) = unsafe { (GetWindowLongPtrW(h, GWL_EXSTYLE) as u32, GetWindowLongPtrW(h, GWL_STYLE) as u32) };
    if ex & (WS_EX_TRANSPARENT.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 {
        return false;
    }
    if ex & WS_EX_TOPMOST.0 != 0 && st & WS_CAPTION.0 != WS_CAPTION.0 {
        return false;
    }
    if ex & WS_EX_LAYERED.0 != 0 {
        let (mut alpha, mut how) = (0u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
        // Fails for a window that is see-through by its picture.
        let read = unsafe { GetLayeredWindowAttributes(h, None, Some(&mut alpha), Some(&mut how)) };
        if read.is_err() || (how.contains(LWA_ALPHA) && alpha < 250) {
            return false;
        }
    }
    !matches!(sys::class_name(h).as_str(), "Progman" | "WorkerW")
}

/// Windows lie over the whole work area of the primary monitor, one maximised or several beside each other, in front or not.
/// Full screen is `fullscreen_in_front`.
pub fn covered() -> bool {
    unsafe extern "system" fn each(h: HWND, found: LPARAM) -> BOOL {
        if !unsafe { IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() } {
            return true.into();
        }
        let (mut cloaked, mut r) = (0u32, RECT::default());
        let hidden = unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4) }.is_ok() && cloaked != 0;
        if !hidden && solid(h) {
            // What one sees of it: the rectangle of a window has an invisible border.
            let seen = unsafe { DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32) };
            if seen.is_ok() || unsafe { GetWindowRect(h, &mut r) }.is_ok() {
                unsafe { &mut *(found.0 as *mut Vec<Rect>) }.push(Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top });
            }
        }
        true.into()
    }
    let _px = sys::PhysicalPixels::enter();
    let Some((_, work)) = sys::monitor_rects(sys::primary()) else { return false };
    let mut found: Vec<Rect> = Vec::new();
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut found as isize)) };
    covers(Rect { x: work.left, y: work.top, w: work.right - work.left, h: work.bottom - work.top }, &found)
}

/// Not plugged in. A PC without a battery never is "on battery".
pub fn on_battery() -> bool {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s) }.is_ok() && s.ACLineStatus == 0
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Signal {
    /// Resolution, scale or monitors.
    Display,
    /// Theme, high contrast or pointers of Windows.
    Theme,
    Locked(bool),
    /// The screen went dark (false) or light. Comes once at the start, too.
    Screen(bool),
    /// Back from sleep.
    Resumed,
    /// Plugged in or out, or the battery has another level.
    Power,
    /// Explorer started again. Windows also says so when only the scale changed.
    Explorer,
}

/// Stops when dropped.
pub struct Listener(pump::Stop);
impl Drop for Listener {
    fn drop(&mut self) {
        (self.0)();
    }
}

type Tell = Box<dyn Fn(Signal)>;
thread_local! {
    static TELL: RefCell<Option<Tell>> = const { RefCell::new(None) };
    static EXPLORER: Cell<u32> = const { Cell::new(0) };
}

/// Calls `tell` from a thread of its own; it must not take long.
pub fn listen(tell: impl Fn(Signal) + Send + 'static) -> Result<Listener, String> {
    pump::spawn("signals", move || {
        TELL.with(|t| *t.borrow_mut() = Some(Box::new(tell)));
        EXPLORER.set(unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
        Ears::new()
    })
    .map(Listener)
}

/// A hidden window of its own: broadcasts do not reach message-only windows.
struct Ears(HWND, Option<HPOWERNOTIFY>);
impl Ears {
    fn new() -> Result<Ears, String> {
        let failed = |e: windows::core::Error| format!("no window for signals: {e}");
        unsafe {
            let instance = GetModuleHandleW(None).map_err(failed)?.into();
            let class = WNDCLASSW { lpfnWndProc: Some(hear), hInstance: instance, lpszClassName: w!("MacIntoPcSignals"), ..Default::default() };
            RegisterClassW(&class); // fails when it is there already, which is fine
            let ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let h = CreateWindowExW(ex, class.lpszClassName, None, WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None).map_err(failed)?;
            // GUID_CONSOLE_DISPLAY_STATE
            const DISPLAY: GUID = GUID::from_u128(0x6fe69556_704a_47a0_8f24_c28d936fda47);
            let power = RegisterPowerSettingNotification(HANDLE(h.0), &DISPLAY, DEVICE_NOTIFY_WINDOW_HANDLE).ok();
            if WTSRegisterSessionNotification(h, NOTIFY_FOR_THIS_SESSION).is_err() {
                SetTimer(Some(h), 1, 5000, None); // right after logon its service may not run yet
            }
            Ok(Ears(h, power))
        }
    }
}
impl Drop for Ears {
    fn drop(&mut self) {
        TELL.with(|t| t.borrow_mut().take());
        unsafe {
            if let Some(p) = self.1.take() {
                let _ = UnregisterPowerSettingNotification(p);
            }
            let _ = WTSUnRegisterSessionNotification(self.0);
            let _ = DestroyWindow(self.0);
        }
    }
}

/// Is this WM_SETTINGCHANGE about colours, contrast or pointers? `text` is what it names.
fn about_theme(what: u32, text: &str) -> bool {
    /// The size of the pointer, from the settings of Windows. It has no name in the headers.
    const POINTER_SIZE: u32 = 0x2029;
    [SPI_SETCURSORS.0, SPI_SETHIGHCONTRAST.0, POINTER_SIZE].contains(&what) || matches!(text, "ImmersiveColorSet" | "WindowsThemeElement")
}

unsafe extern "system" fn hear(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let say = |s: Signal| {
        TELL.with(|t| {
            if let Some(tell) = t.borrow().as_ref() {
                tell(s);
            }
        })
    };
    match msg {
        WM_DISPLAYCHANGE => say(Signal::Display),
        WM_THEMECHANGED => say(Signal::Theme),
        WM_SETTINGCHANGE => {
            let text = if lp.0 == 0 { String::new() } else { unsafe { PCWSTR(lp.0 as *const u16).to_string() }.unwrap_or_default() };
            if about_theme(wp.0 as u32, &text) {
                say(Signal::Theme);
            }
        }
        WM_WTSSESSION_CHANGE => match wp.0 as u32 {
            WTS_SESSION_LOCK => say(Signal::Locked(true)),
            WTS_SESSION_UNLOCK => say(Signal::Locked(false)),
            _ => {}
        },
        WM_POWERBROADCAST => {
            match wp.0 as u32 {
                PBT_APMPOWERSTATUSCHANGE => say(Signal::Power),
                PBT_APMRESUMEAUTOMATIC => say(Signal::Resumed),
                // 0 off, 1 on, 2 dimmed. Only the state of the display was asked for.
                PBT_POWERSETTINGCHANGE if lp.0 != 0 => {
                    say(Signal::Screen(unsafe { (*(lp.0 as *const POWERBROADCAST_SETTING)).Data[0] } != 0))
                }
                _ => {}
            }
            return LRESULT(1);
        }
        WM_TIMER => {
            if unsafe { WTSRegisterSessionNotification(h, NOTIFY_FOR_THIS_SESSION) }.is_ok() {
                let _ = unsafe { KillTimer(Some(h), 1) };
            }
        }
        m if m != 0 && m == EXPLORER.get() => say(Signal::Explorer),
        _ => return unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Kind::*;

    fn new_build(inside: &[(i64, Kind)]) -> Tree {
        Tree { progman: 1, raised: true, inside: inside.to_vec(), workers: vec![] }
    }

    #[test]
    fn since_24h2_between_the_icons_and_the_picture() {
        let t = new_build(&[(2, Icons), (3, Worker)]);
        assert_eq!(plan(&t), Plan::Between { parent: 1, icons: 2, picture: 3 });
        assert_eq!(plan(&new_build(&[(2, Icons)])), Plan::Ask, "not split yet");
        assert_eq!(plan(&new_build(&[(3, Worker), (2, Icons)])), Plan::Ask, "a picture above the icons is not the one");
        assert_eq!(plan(&new_build(&[(3, Worker)])), Plan::Unknown, "no icons at all");
        let mut with_strangers = t.clone();
        with_strangers.workers = vec![(8, false), (9, true), (10, false)];
        assert_eq!(plan(&with_strangers), plan(&t), "the old way is not used there");
    }

    #[test]
    fn before_24h2_into_the_window_under_the_one_with_the_icons() {
        let old = |inside: &[(i64, Kind)], workers: &[(i64, bool)]| Tree { progman: 1, raised: false, inside: inside.to_vec(), workers: workers.to_vec() };
        assert_eq!(plan(&old(&[(2, Icons)], &[])), Plan::Ask);
        assert_eq!(plan(&old(&[(2, Icons)], &[(5, false)])), Plan::Ask, "a WorkerW of something else");
        assert_eq!(plan(&old(&[], &[(4, false), (5, true), (6, false)])), Plan::Inside { parent: 6 });
        assert_eq!(plan(&old(&[], &[(6, false), (5, true)])), Plan::Ask);
        assert_eq!(plan(&old(&[], &[(6, false)])), Plan::Unknown);
    }

    #[test]
    fn nothing_while_explorer_is_away() {
        assert_eq!(plan(&Tree::default()), Plan::Unknown);
        assert!(!lies_right(&Tree::default(), 7, 1));
    }

    #[test]
    fn notices_when_it_no_longer_lies_right() {
        assert!(lies_right(&new_build(&[(2, Icons), (7, Other), (3, Worker)]), 7, 1));
        assert!(lies_right(&new_build(&[(2, Icons), (8, Other), (7, Other), (3, Worker)]), 7, 1), "a stranger between is no harm");
        assert!(!lies_right(&new_build(&[(7, Other), (2, Icons), (3, Worker)]), 7, 1), "over the icons");
        assert!(!lies_right(&new_build(&[(2, Icons), (3, Worker), (7, Other)]), 7, 1), "under the picture");
        assert!(!lies_right(&new_build(&[(2, Icons), (3, Worker)]), 7, 0), "not in there");
        assert!(!lies_right(&new_build(&[(12, Icons), (13, Worker)]), 7, 99), "Explorer started again");
        let old = Tree { progman: 1, raised: false, inside: vec![], workers: vec![(5, true), (6, false)] };
        assert!(lies_right(&old, 7, 6) && !lies_right(&old, 7, 5));
    }

    #[test]
    fn a_window_of_nobody_or_of_others_is_refused() {
        assert!(!put_behind_icons(0) && !still_there(0));
        let desktop = sys::raw(unsafe { GetDesktopWindow() });
        assert!(!put_behind_icons(desktop), "not ours");
        take_out(desktop);
        hide_soon(desktop);
    }

    #[test]
    fn halves_beside_each_other_cover_the_desktop() {
        let r = |x, y, w, h| Rect { x, y, w, h };
        let area = r(0, 34, 1920, 1000);
        assert!(!covers(area, &[]));
        assert!(covers(area, &[r(-8, 26, 1936, 1016)]), "maximised");
        assert!(covers(area, &[r(0, 34, 960, 1000), r(960, 34, 960, 1000)]));
        assert!(covers(area, &[r(0, 34, 959, 1000), r(961, 34, 959, 500), r(961, 535, 959, 499)]), "a thin gap is nothing to look at");
        assert!(!covers(area, &[r(0, 34, 960, 1000)]), "one half");
        assert!(!covers(area, &[r(0, 34, 960, 1000), r(960, 34, 960, 700)]), "a part of the right half is free");
        assert!(!covers(area, &[r(200, 200, 1500, 700)]));
        let second = r(-1280, 0, 1280, 1000);
        assert!(covers(second, &[r(-1280, 0, 640, 1000), r(-640, 0, 640, 1000)]) && !covers(second, &[r(0, 0, 1280, 1000)]), "left of the first screen");
        assert!(!covers(r(0, 0, 0, 0), &[]), "no screen");
    }

    /// Two threads with hidden windows play Explorer and Mac_into_pc; the moves come from a third, as in Mac_into_pc.
    /// The time in ms that a change of focus between two windows of ours takes while the other thread hangs.
    fn focus_while_the_other_hangs(parted: bool) -> u128 {
        use std::sync::mpsc::channel;
        use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
        const HANGS: u64 = 1500;
        let make = || unsafe { CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("STATIC"), None, WS_POPUP, 0, 0, 10, 10, None, None, None, None) }.unwrap();
        fn pump(until: impl Fn() -> bool) {
            let mut m = MSG::default();
            while !until() {
                while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
                    unsafe { DispatchMessageW(&m) };
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        let ((tell_p, hear_p), (hang, hangs), (hung, is_hung), (tell_c, hear_c), (go, went)) = (channel(), channel::<()>(), channel::<()>(), channel(), channel::<()>());
        let other = std::thread::spawn(move || {
            let p = make();
            let _ = unsafe { SetFocus(Some(p)) };
            tell_p.send(sys::raw(p)).unwrap();
            pump(|| hangs.try_recv().is_ok());
            hung.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(HANGS));
            let end = Instant::now() + Duration::from_millis(300);
            pump(|| Instant::now() > end);
            let _ = unsafe { DestroyWindow(p) };
        });
        let ours = std::thread::spawn(move || {
            let (c, second) = (make(), make());
            tell_c.send(sys::raw(c)).unwrap();
            pump(|| went.try_recv().is_ok());
            let t = Instant::now();
            let _ = unsafe { SetFocus(Some(second)) };
            let took = t.elapsed().as_millis();
            unsafe {
                let _ = SetParent(c, None);
                let _ = DestroyWindow(c);
                let _ = DestroyWindow(second);
            }
            took
        });
        let (p, c) = (hear_p.recv().unwrap(), hear_c.recv().unwrap());
        lay_into(sys::hwnd(c), sys::hwnd(p)).unwrap();
        if parted {
            assert_eq!(keep_apart(c), Ok(true), "SetParent joined them");
            assert_eq!(keep_apart(c), Ok(false), "and now they are apart");
        }
        hang.send(()).unwrap();
        is_hung.recv().unwrap();
        go.send(()).unwrap();
        let took = ours.join().unwrap();
        other.join().unwrap();
        took
    }

    #[test]
    fn a_hung_explorer_does_not_hold_our_windows() {
        let (joined, apart) = (focus_while_the_other_hangs(false), focus_while_the_other_hangs(true));
        println!("focus between two windows of ours while the other thread hangs: joined {joined} ms, parted {apart} ms");
        assert!(joined > 700, "without parting it waits, or this test measures nothing: {joined}");
        assert!(apart < 300, "{apart}");
    }

    #[test]
    fn only_some_changes_of_settings_count() {
        assert!(about_theme(SPI_SETCURSORS.0, "") && about_theme(0, "ImmersiveColorSet"));
        assert!(!about_theme(0, "Environment") && !about_theme(SPI_SETWORKAREA.0, ""));
    }
}
