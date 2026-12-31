use crate::sys::{self, Com, Handle, PhysicalPixels};
use crate::{Rect, WindowInfo};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::thread::sleep;
use std::time::Duration;
use windows::core::{w, BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC, CLR_INVALID};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::Variant::VT_EMPTY;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_MOUSE};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::{IShellDispatch4, IShellItem, Shell, SHCreateItemFromParsingName, ShellExecuteW, SIGDN_NORMALDISPLAY};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetAncestor, GetCursorPos, GetForegroundWindow, GetLastActivePopup,
    GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextW, InternalGetWindowText, IsGUIThread, IsHungAppWindow, IsIconic,
    IsWindowVisible, IsZoomed, PostMessageW, SetForegroundWindow, SetWindowPos, ShowWindowAsync, SystemParametersInfoW,
    GA_ROOTOWNER, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WS_EX_TOPMOST, GWL_EXSTYLE, GWL_STYLE, GW_OWNER, SPI_GETDESKWALLPAPER, SW_MINIMIZE, SW_RESTORE, SW_SHOWMINNOACTIVE,
    SW_SHOWNORMAL, WM_CLOSE, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TRANSPARENT,
};

const FRAME_CLASS: &str = "ApplicationFrameWindow";
const FRAME_HOST: &str = "applicationframehost.exe";

/// Desktop, taskbars and the passing surfaces of Windows itself (Start, task view, flyouts).
/// A top-level CoreWindow is always one of those: apps keep theirs inside an ApplicationFrameWindow.
const SHELL_CLASSES: [&str; 10] = [
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Windows.UI.Core.CoreWindow",
    "XamlExplorerHostIslandWindow",
    "MultitaskingViewFrame",
    "ForegroundStaging",
    "TopLevelWindowForOverflowXamlIsland",
    "Shell_InputSwitchTopLevelWindow",
];
/// Programs whose windows are always part of the Windows shell, whatever class they use.
const SHELL_EXES: [&str; 7] = [
    "startmenuexperiencehost.exe",
    "searchhost.exe",
    "shellexperiencehost.exe",
    "shellhost.exe",
    "textinputhost.exe",
    "lockapp.exe",
    "logonui.exe",
];

// ---------------------------------------------------------------- our own app windows

/// The app id on every window of our Finder.
pub const FINDER_ID: &str = "MacIntoPc.Finder";
/// Our settings window.
pub const SETTINGS_ID: &str = "MacIntoPc.Settings";
const EXPLORER: &str = "C:\\Windows\\explorer.exe";
const WINDOWS_SETTINGS: &str =
    "shell:AppsFolder\\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel";

/// Windows of our own that count like those of any app. Everything else of ours (bars, popups, the clock screen) never does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Own {
    Finder,
    Settings,
}
impl Own {
    fn of(title: &str, aumid: impl FnOnce() -> String) -> Option<Own> {
        match title {
            "Finder" => return Some(Own::Finder),
            "Mac_into_pc settings" | "System Settings" => return Some(Own::Settings),
            _ => {}
        }
        // A Finder window may carry the name of its folder.
        match aumid().as_str() {
            FINDER_ID => Some(Own::Finder),
            SETTINGS_ID => Some(Own::Settings),
            _ => None,
        }
    }

    /// Title, app id, name and target, by which the dock and the menu bar go: our Finder stands under the same icon as
    /// Explorer, our settings under that of the Windows settings.
    fn describe(self, title: String) -> (String, &'static str, &'static str, &'static str) {
        match self {
            Own::Finder => (title, FINDER_ID, "Finder", EXPLORER),
            Own::Settings => ("System Settings".into(), SETTINGS_ID, "System Settings", WINDOWS_SETTINGS),
        }
    }
}

/// Never sends a message: whoever asks may be a thread that the thread of our windows is waiting for.
fn own(h: HWND) -> Option<Own> {
    if !sys::is_ours(sys::window_ids(h).0) {
        return None;
    }
    Own::of(&title_of(h), || {
        let _com = Com::enter(COINIT_MULTITHREADED);
        window_aumid(h)
    })
}

/// Which of our app windows this is; None for every other window, ours or not.
pub fn own_window(hwnd: i64) -> Option<Own> {
    own(sys::hwnd(hwnd))
}

/// Our app windows on the screen and whether they are minimized. The watcher hears nothing of our own windows.
pub fn own_windows() -> Vec<(i64, bool)> {
    let _com = Com::enter(COINIT_MULTITHREADED); // once for all of them
    let mine = |h: &HWND| sys::is_ours(sys::window_ids(*h).0) && is_app_window(*h);
    let mut all: Vec<_> = top_level().into_iter().filter(mine).map(|h| (sys::raw(h), is_iconic(h))).collect();
    all.sort_unstable(); // not front to back: another order is no news
    all
}

// ---------------------------------------------------------------- which windows count

fn title_of(h: HWND) -> String {
    let mut buf = [0u16; 1024];
    // GetWindowText would send a message to a window of our own process and wait for its thread.
    let ours = sys::is_ours(sys::window_ids(h).0);
    let n = unsafe { if ours { InternalGetWindowText(h, &mut buf) } else { GetWindowTextW(h, &mut buf) } };
    String::from_utf16_lossy(&buf[..(n.max(0) as usize).min(buf.len())]).trim().to_string()
}

pub(crate) fn has_title(h: HWND) -> bool {
    !title_of(h).is_empty()
}

fn is_cloaked(h: HWND) -> bool {
    let mut cloaked = 0u32;
    let size = size_of::<u32>() as u32;
    let read = unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size) };
    read.is_ok() && cloaked != 0
}

fn is_iconic(h: HWND) -> bool {
    unsafe { IsIconic(h) }.as_bool()
}

/// Kind and style only: a top-level window that gets a taskbar button once it has a title.
/// Of our own windows only those of `Own`.
pub(crate) fn is_app_kind(h: HWND) -> bool {
    let (pid, _) = sys::window_ids(h);
    if pid == 0 || !unsafe { IsWindowVisible(h) }.as_bool() {
        return false;
    }
    let ex = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32;
    has_button(ex, || unsafe { GetWindow(h, GW_OWNER) }.is_ok())
        && !SHELL_CLASSES.contains(&sys::class_name(h).as_str())
        // Last: this asks the shell, and there are two of our strips for every window of another program.
        && (!sys::is_ours(pid) || own(h).is_some())
}

fn has_button(ex: u32, owned: impl FnOnce() -> bool) -> bool {
    // Click-through overlays: the mouse passes through them, so nobody can use them as a window.
    let click_through = WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0;
    if ex & click_through == click_through {
        return false;
    }
    ex & WS_EX_APPWINDOW.0 != 0 || (ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) == 0 && !owned())
}

pub(crate) fn is_app_window(h: HWND) -> bool {
    is_app_kind(h) && has_title(h) && !is_cloaked(h)
}

/// It is seen, or would be if nothing lay over it.
pub(crate) fn on_screen(h: HWND) -> bool {
    unsafe { IsWindowVisible(h) }.as_bool() && !is_iconic(h) && !is_cloaked(h)
}

/// The same for all windows of one app, as they stand together in the Dock. Web apps of a browser are apps of their own.
pub(crate) fn program_of(h: HWND) -> String {
    let w = describe(h, None);
    match (w.aumid.is_empty(), w.exe.is_empty()) {
        (false, _) => w.aumid.to_lowercase(),
        (_, false) => w.exe.to_lowercase(),
        _ => format!("process {}", sys::window_ids(h).0),
    }
}

/// The window the user sees in front, unless it is the desktop, a shell surface, a bar or a popup of ours.
/// For a dialog this is the app window it belongs to.
fn front_window() -> Option<HWND> {
    let front = unsafe { GetForegroundWindow() };
    let (pid, _) = sys::window_ids(front);
    if front.is_invalid() || pid == 0 || is_cloaked(front) {
        return None;
    }
    if !unsafe { IsWindowVisible(front) }.as_bool() || SHELL_CLASSES.contains(&sys::class_name(front).as_str()) {
        return None;
    }
    let mut h = front;
    for _ in 0..16 {
        if is_app_window(h) {
            return Some(h);
        }
        match unsafe { GetWindow(h, GW_OWNER) } {
            Ok(owner) => h = owner,
            Err(_) => break,
        }
    }
    if sys::is_ours(pid) {
        return None;
    }
    // A splash screen, a tool palette without an owner and the like: still the app in front.
    let name = file_name_lower(&exe_of(pid));
    (name != "explorer.exe" && !SHELL_EXES.contains(&name.as_str())).then_some(front)
}

// ---------------------------------------------------------------- who owns a window

fn open_process(pid: u32) -> Option<Handle> {
    unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok().map(Handle)
}

/// Text of a known length, without the NUL some calls count in.
fn from_len(buf: &[u16], len: u32) -> String {
    sys::from_wide(&buf[..(len as usize).min(buf.len())])
}

pub(crate) fn exe_of(pid: u32) -> String {
    let Some(process) = open_process(pid) else { return String::new() };
    for size in [1024usize, 32768] {
        let mut buf = vec![0u16; size];
        let mut len = size as u32;
        let read =
            unsafe { QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) };
        if read.is_ok() {
            return from_len(&buf, len);
        }
    }
    String::new()
}

/// AppUserModelID of a packaged process; "" for ordinary programs.
fn package_aumid(pid: u32) -> String {
    let Some(process) = open_process(pid) else { return String::new() };
    let mut buf = [0u16; 512];
    let mut len = buf.len() as u32;
    let r = unsafe { GetApplicationUserModelId(process.0, &mut len, Some(PWSTR(buf.as_mut_ptr()))) };
    if r == ERROR_SUCCESS {
        from_len(&buf, len)
    } else {
        String::new()
    }
}

/// AppUserModelID that was set on the window itself; "" when there is none. Needs COM on this thread.
fn window_aumid(h: HWND) -> String {
    let read = || -> windows::core::Result<String> {
        let store: IPropertyStore = unsafe { SHGetPropertyStoreForWindow(h) }?;
        // The PROPVARIANT clears itself when it goes out of scope.
        let value = unsafe { store.GetValue(&PKEY_AppUserModel_ID) }?;
        if value.vt() == VT_EMPTY {
            return Ok(String::new());
        }
        Ok(sys::take_pwstr(unsafe { PropVariantToStringAlloc(&value) }?))
    };
    read().unwrap_or_default()
}

/// The process of the app inside an ApplicationFrameWindow. None while the app is suspended.
fn framed_pid(frame: HWND) -> Option<u32> {
    let (host, _) = sys::window_ids(frame);
    let core = unsafe { FindWindowExW(Some(frame), None, w!("Windows.UI.Core.CoreWindow"), PCWSTR::null()) }.ok()?;
    let (pid, _) = sys::window_ids(core);
    (pid != 0 && pid != host).then_some(pid)
}

pub(crate) fn describe(h: HWND, front: Option<HWND>) -> WindowInfo {
    let _com = Com::enter(COINIT_MULTITHREADED);
    let title = title_of(h);
    let state = |title, exe, aumid, app_name, target| WindowInfo {
        hwnd: sys::raw(h),
        title,
        exe,
        aumid,
        app_name,
        target,
        minimized: is_iconic(h),
        maximized: fills(h),
        focused: front == Some(h),
    };
    if let Some(own) = own(h) {
        let (title, aumid, name, target) = own.describe(title);
        return state(title, exe_of(sys::window_ids(h).0), aumid.into(), name.into(), target.into());
    }
    let framed = sys::class_name(h) == FRAME_CLASS;
    let pid = if framed { framed_pid(h) } else { None }.unwrap_or(sys::window_ids(h).0);
    let mut exe = exe_of(pid);
    if framed && file_name_lower(&exe) == FRAME_HOST {
        // Only the frame is known, and that is not the app.
        exe = String::new();
    }

    let mut aumid = window_aumid(h);
    // The id the app can be started with. The frame of a Store app carries it; a desktop app from a package may set
    // a private id on its window, so there the package comes first ("Family_hash!App").
    let id = if framed {
        if aumid.is_empty() { package_aumid(pid) } else { aumid.clone() }
    } else if exe.to_ascii_lowercase().contains("\\windowsapps\\") {
        let id = package_aumid(pid);
        if id.is_empty() && aumid.contains('!') { aumid.clone() } else { id }
    } else {
        String::new()
    };
    if aumid.is_empty() {
        aumid = id.clone();
    }
    let target = if id.is_empty() { exe.clone() } else { format!("shell:AppsFolder\\{id}") };
    let app_name = friendly_name(&exe, &target, &title);
    state(title, exe, aumid, app_name, target)
}

fn file_name_lower(path: &str) -> String {
    path.rsplit('\\').next().unwrap_or(path).to_lowercase()
}

fn file_stem(path: &str) -> String {
    Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

// ---------------------------------------------------------------- friendly names

/// Friendly names by exe path or by shell target, because reading them touches the disk.
static NAMES: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

fn names() -> MutexGuard<'static, HashMap<String, String>> {
    NAMES.lock().unwrap_or_else(PoisonError::into_inner)
}

fn cached(key: &str, read: impl FnOnce() -> Option<String>) -> String {
    let known = names().get(key).cloned();
    known.unwrap_or_else(|| {
        // The lock is not held while the disk is read.
        let name = read().unwrap_or_default();
        names().insert(key.to_string(), name.clone());
        name
    })
}

fn friendly_name(exe: &str, target: &str, title: &str) -> String {
    let mut name = String::new();
    // Packaged apps: the name in the app list ("Snipping Tool", where the exe says "SnippingTool.exe").
    if target.starts_with("shell:") {
        name = cached(target, || shell_display_name(target));
    }
    if name.is_empty() && !exe.is_empty() {
        name = cached(exe, || {
            // The file calls itself "Windows Explorer"; people know it by its name in the app list, in their language.
            let explorer = file_stem(exe).eq_ignore_ascii_case("explorer");
            let listed = explorer.then(|| shell_display_name("shell:AppsFolder\\Microsoft.Windows.Explorer")).flatten();
            listed.or_else(|| file_description(exe))
        });
    }
    if name.is_empty() {
        name = file_stem(exe);
    }
    if name.is_empty() {
        name = title.to_string();
    }
    name
}

/// Name of an entry in the Windows app list. Needs COM on this thread.
fn shell_display_name(target: &str) -> Option<String> {
    let path = sys::wide(target);
    let item: IShellItem = unsafe { SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None) }.ok()?;
    let name = sys::take_pwstr(unsafe { item.GetDisplayName(SIGDN_NORMALDISPLAY) }.ok()?);
    Some(name.trim().to_string()).filter(|n| !n.is_empty())
}

fn file_description(exe: &str) -> Option<String> {
    let path = sys::wide(exe);
    let size = unsafe { GetFileVersionInfoSizeW(PCWSTR(path.as_ptr()), None) };
    if size == 0 {
        return None;
    }
    // u32 storage: the block holds 32-bit aligned structures.
    let mut block = vec![0u32; (size as usize).div_ceil(4)];
    unsafe { GetFileVersionInfoW(PCWSTR(path.as_ptr()), None, size, block.as_mut_ptr().cast()) }.ok()?;

    let mut languages: Vec<(u16, u16)> = Vec::new();
    if let Some(list) = version_value(&block, "\\VarFileInfo\\Translation", 2) {
        languages.extend(list.as_chunks::<2>().0.iter().map(|&[lang, page]| (lang, page)));
    }
    languages.extend([(0x0409, 0x04b0), (0x0409, 0x04e4), (0x0000, 0x04b0)]);
    languages.iter().find_map(|(lang, page)| {
        let query = format!("\\StringFileInfo\\{lang:04x}{page:04x}\\FileDescription");
        let text = sys::from_wide(version_value(&block, &query, 1)?).trim().to_string();
        (!text.is_empty()).then_some(text)
    })
}

/// A value inside a version block as 16-bit units. Windows gives the length of binary values in bytes
/// (`unit` 2) and of texts in characters (`unit` 1).
fn version_value<'a>(block: &'a [u32], query: &str, unit: usize) -> Option<&'a [u16]> {
    let query = sys::wide(query);
    let mut at: *mut core::ffi::c_void = core::ptr::null_mut();
    let mut len = 0u32;
    let found = unsafe { VerQueryValueW(block.as_ptr().cast(), PCWSTR(query.as_ptr()), &mut at, &mut len) };
    if !found.as_bool() || at.is_null() || len == 0 {
        return None;
    }
    // Stay inside the block even if the file lies about its lengths.
    let start = (at as usize).checked_sub(block.as_ptr() as usize)?;
    let room = size_of_val(block).checked_sub(start)? / 2;
    let count = (len as usize / unit).min(room);
    // SAFETY: `at` lies `start` bytes into `block`, is 2-byte aligned, and `count` units fit in what is left.
    (start % 2 == 0).then(|| unsafe { core::slice::from_raw_parts(at as *const u16, count) })
}

// ---------------------------------------------------------------- public: lists

unsafe extern "system" fn collect(h: HWND, out: LPARAM) -> BOOL {
    // SAFETY: `out` is the Vec that top_level() keeps alive for the whole call.
    unsafe { (*(out.0 as *mut Vec<HWND>)).push(h) };
    true.into()
}

/// Every top-level window, front to back.
pub(crate) fn top_level() -> Vec<HWND> {
    let mut all: Vec<HWND> = Vec::with_capacity(512);
    let _ = unsafe { EnumWindows(Some(collect), LPARAM((&raw mut all) as isize)) };
    all
}

/// The app windows on the screen, front to back; not the minimized ones.
pub(crate) fn app_windows() -> impl Iterator<Item = HWND> {
    top_level().into_iter().filter(|&h| !is_iconic(h) && is_app_window(h))
}

/// Real, user-visible top-level app windows (what Alt+Tab would show), front to back.
/// Skips cloaked, tool, owned and untitled windows, and of our own process all but the Finder and the settings.
pub fn list_windows() -> Vec<WindowInfo> {
    // Held for the whole list, so COM is not started and stopped again for each window.
    let _com = Com::enter(COINIT_MULTITHREADED);
    let front = front_window();
    top_level().into_iter().filter(|&h| is_app_window(h)).map(|h| describe(h, front)).collect()
}
/// The window in front, or None for the desktop, shell surfaces and our own bars and popups.
pub fn foreground() -> Option<WindowInfo> {
    let front = front_window()?;
    Some(describe(front, Some(front)))
}

// ---------------------------------------------------------------- public: actions

fn root_owner(h: HWND) -> HWND {
    unsafe { GetAncestor(h, GA_ROOTOWNER) }
}

/// Focus can take a moment to arrive, so look a few times.
fn came_to_front(h: HWND) -> bool {
    for attempt in 0..6 {
        if attempt > 0 {
            sleep(Duration::from_millis(10));
        }
        let front = unsafe { GetForegroundWindow() };
        if front == h || (!front.is_invalid() && root_owner(front) == root_owner(h)) {
            return true;
        }
    }
    false
}

/// Shares the input state of another thread until dropped.
struct SharedInput(u32, u32);
impl SharedInput {
    fn with(other: u32) -> Option<SharedInput> {
        let me = unsafe { GetCurrentThreadId() };
        if other == 0 || other == me || !unsafe { IsGUIThread(true) }.as_bool() {
            return None;
        }
        unsafe { AttachThreadInput(me, other, true) }.as_bool().then_some(SharedInput(me, other))
    }
}
impl Drop for SharedInput {
    fn drop(&mut self) {
        let _ = unsafe { AttachThreadInput(self.0, self.1, false) };
    }
}

/// Restore if minimized and bring to front. True when it ended up in front.
pub fn focus_window(hwnd: i64) -> bool {
    let h = sys::hwnd(hwnd);
    if !sys::is_window(h) {
        return false;
    }
    let hung = unsafe { IsHungAppWindow(h) }.as_bool();
    if is_iconic(h) {
        // Never the waiting call: an app that does not answer would freeze us too.
        let _ = unsafe { ShowWindowAsync(h, SW_RESTORE) };
        for _ in 0..30 {
            if !is_iconic(h) {
                break;
            }
            sleep(Duration::from_millis(10));
        }
    }
    // With a dialog open, the dialog is what can take the focus.
    let popup = unsafe { GetLastActivePopup(h) };
    let goal = if !popup.is_invalid() && unsafe { IsWindowVisible(popup) }.as_bool() { popup } else { h };

    if unsafe { SetForegroundWindow(goal) }.as_bool() && came_to_front(goal) {
        return true;
    }
    // Refused: ask again as part of the input queue that has the focus now. Never with an app that hangs,
    // because sharing its queue would hang us too.
    let front = unsafe { GetForegroundWindow() };
    if !hung && !front.is_invalid() && !unsafe { IsHungAppWindow(front) }.as_bool() {
        let _shared = SharedInput::with(sys::window_ids(front).1);
        let flags = SWP_ASYNCWINDOWPOS | SWP_NOMOVE | SWP_NOSIZE;
        let _ = unsafe { SetWindowPos(goal, Some(HWND_TOP), 0, 0, 0, 0, flags) };
        let _ = unsafe { SetForegroundWindow(goal) };
    }
    if came_to_front(goal) {
        return true;
    }
    // Still refused: only the program that had the last input may take the front, and that was another one, such as the
    // Explorer whose folder we show now. An empty mouse message is an input too: nothing moves, and no key opens a menu.
    empty_input();
    if unsafe { SetForegroundWindow(goal) }.as_bool() && came_to_front(goal) {
        return true;
    }
    // Without the keys, but not hidden behind the others: the way over "always on top" is open to everybody.
    if !hung && sys::is_ours(sys::window_ids(goal).0) && unsafe { GetWindowLongPtrW(goal, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 == 0 {
        for place in [HWND_TOPMOST, HWND_NOTOPMOST] {
            let _ = unsafe { SetWindowPos(goal, Some(place), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        }
    }
    false
}
fn empty_input() {
    let nothing = INPUT { r#type: INPUT_MOUSE, ..Default::default() };
    unsafe { SendInput(&[nothing], size_of::<INPUT>() as i32) };
}
pub fn minimize_window(hwnd: i64) -> bool {
    let h = sys::hwnd(hwnd);
    sys::is_window(h) && unsafe { ShowWindowAsync(h, SW_MINIMIZE) }.as_bool()
}
/// Polite close (WM_CLOSE posted, never kills a process).
pub fn close_window(hwnd: i64) -> bool {
    let h = sys::hwnd(hwnd);
    sys::is_window(h) && unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok()
}

/// What show_desktop() has put down and not brought back, front to back.
static DOWN: Mutex<Vec<i64>> = Mutex::new(Vec::new());
/// Windows that stayed up although they were asked to go: of a program with more rights than ours, or one that hangs. Without this
/// the desktop would never count as shown, and nothing would come back.
static STAYS: Mutex<Vec<i64>> = Mutex::new(Vec::new());

fn list(m: &'static Mutex<Vec<i64>>) -> MutexGuard<'static, Vec<i64>> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
/// Looks every 10 ms, at most so long.
fn within(ms: u64, done: impl Fn() -> bool) -> bool {
    (0..ms / 10).any(|_| done() || { sleep(Duration::from_millis(10)); false }) || done()
}

/// Minimizes all windows; when none is open, brings back what this has put down: every window as it was, in the old order, the
/// old front one in front. What the user had minimized stays down. It may wait for slow programs, about a second at the most:
/// not on the thread of a window.
pub fn show_desktop() {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let stays = list(&STAYS).clone();
    let open: Vec<HWND> = app_windows().filter(|&h| !stays.contains(&sys::raw(h))).collect();
    if open.is_empty() { bring_back() } else { put_down(&open) }
}

fn put_down(open: &[HWND]) {
    let raws: Vec<i64> = open.iter().map(|&h| sys::raw(h)).collect();
    {
        // Something new was opened over the desktop: what lies down already comes back together with it, behind it.
        let mut down = list(&DOWN);
        down.retain(|r| sys::is_window(sys::hwnd(*r)) && is_iconic(sys::hwnd(*r)) && !raws.contains(r));
        down.splice(0..0, raws);
    }
    // The ones behind go without passing the focus around; the front one last, so Windows picks what comes next once.
    for &h in open[1..].iter().rev() {
        let _ = unsafe { ShowWindowAsync(h, SW_SHOWMINNOACTIVE) };
    }
    let _ = unsafe { ShowWindowAsync(open[0], SW_MINIMIZE) };
    let up = |h: &HWND| sys::is_window(*h) && unsafe { IsWindowVisible(*h) }.as_bool() && !is_iconic(*h);
    within(500, || !open.iter().any(up));
    let mut stays = list(&STAYS);
    stays.retain(|r| sys::is_window(sys::hwnd(*r)));
    stays.extend(open.iter().filter(|h| up(h)).map(|&h| sys::raw(h)));
}

fn bring_back() {
    list(&STAYS).clear();
    let mut down = std::mem::take(&mut *list(&DOWN));
    down.retain(|r| sys::is_window(sys::hwnd(*r)) && is_iconic(sys::hwnd(*r)));
    // On another virtual desktop: brought back from here it would take the user there.
    let (away, here): (Vec<i64>, Vec<i64>) = down.into_iter().partition(|r| is_cloaked(sys::hwnd(*r)));
    list(&DOWN).extend(away);
    let here: Vec<HWND> = here.into_iter().map(sys::hwnd).collect();
    let Some(&front) = here.first() else { return explorer_brings_back() };
    // Back to front. SW_RESTORE makes a window large again that was so before.
    for &h in here.iter().rev() {
        let _ = unsafe { ShowWindowAsync(h, SW_RESTORE) };
    }
    within(700, || !here.iter().any(|&h| is_iconic(h)));
    focus_window(sys::raw(front));
    // Every program does it in its own time, and the last one lies on top.
    let up: Vec<HWND> = here.into_iter().filter(|&h| !is_iconic(h)).collect();
    in_order(&up);
}

/// Nothing of ours lies down. When Explorer has shown the desktop (Win+D, or in some other way), it keeps its own list and brings them back.
/// Not when the user has minimized them one by one: asked then, Explorer would put down even what has no taskbar button.
fn explorer_brings_back() {
    let down = |h: &HWND| is_iconic(*h) && is_app_window(*h);
    // Its taskbar is only found on the desktop where the user is: a test elsewhere must not reach that.
    let there = unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.is_ok_and(|h| !h.is_invalid());
    if !crate::upright::by_explorer() || cfg!(test) || !there || !top_level().iter().any(down) {
        return;
    }
    let _com = Com::enter(COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    let shell: windows::core::Result<IShellDispatch4> = unsafe { CoCreateInstance(&Shell, None, CLSCTX_INPROC_SERVER) };
    let _ = shell.and_then(|s| unsafe { s.ToggleDesktop() });
}
/// Does something lie down that only `show_desktop` can bring back? For the keyboard hook: it waits for nobody.
pub(crate) fn has_put_down() -> bool {
    DOWN.try_lock().is_ok_and(|down| down.iter().any(|&r| sys::is_window(sys::hwnd(r)) && is_iconic(sys::hwnd(r))))
}

/// These windows one behind the other, the first where it is.
fn in_order(all: &[HWND]) {
    let now = || top_level().into_iter().filter(|h| all.contains(h)).collect::<Vec<_>>();
    for _ in 0..2 {
        if now() == all {
            return;
        }
        for pair in all.windows(2) {
            let flags = SWP_ASYNCWINDOWPOS | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            let _ = unsafe { SetWindowPos(pair[1], Some(pair[0]), 0, 0, 0, 0, flags) };
            within(60, || now().windows(2).any(|w| w == pair));
        }
    }
}

/// A window has come up again without show_desktop(): from now on it is the user's own matter.
pub(crate) fn came_up(h: HWND) {
    if !is_iconic(h) {
        crate::upright::came_up(h);
        list(&DOWN).retain(|&r| r != sys::raw(h));
    }
}

/// Launch an exe, .lnk, folder, document, URL or "shell:AppsFolder\\<aumid>". Not elevated, no console flash.
pub fn launch(target: &str, args: Option<&str>) -> Result<(), String> {
    let target = target.trim();
    if target.is_empty() || target.contains('\0') || args.is_some_and(|a| a.contains('\0')) {
        return Err("nothing to open".into());
    }
    let _com = Com::enter(COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    let file = sys::wide(target);
    let params = args.filter(|a| !a.trim().is_empty()).map(sys::wide);
    // Programs expect to start in their own folder, as from a shortcut.
    let folder = Path::new(target)
        .parent()
        .filter(|_| target.to_ascii_lowercase().ends_with(".exe") && Path::new(target).is_absolute())
        .map(|p| sys::wide(&p.to_string_lossy()));
    let or_null = |v: &Option<Vec<u16>>| v.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr()));
    let code = unsafe {
        ShellExecuteW(None, w!("open"), PCWSTR(file.as_ptr()), or_null(&params), or_null(&folder), SW_SHOWNORMAL)
    }
    .0 as isize;
    if code > 32 {
        Ok(())
    } else {
        Err(format!("could not open {target}: {}", launch_error(code)))
    }
}

/// Plain words for the codes of ShellExecute (32 and below are failures).
fn launch_error(code: isize) -> String {
    match code {
        2 | 3 => "it was not found".into(),
        5 => "access was denied or the start was cancelled".into(),
        0 | 8 => "Windows is out of memory".into(),
        11 => "the program file is damaged".into(),
        26 => "the file is in use by another program".into(),
        27 | 31 => "no app is set to open this kind of file".into(),
        n => format!("Windows error {n}"),
    }
}

// ---------------------------------------------------------------- public: screen

/// Maximized by Windows, or large under a title strip of ours: for the user that is the same.
pub(crate) fn fills(h: HWND) -> bool {
    unsafe { IsZoomed(h) }.as_bool() || crate::caps::zoomed(sys::raw(h))
}

/// Colour of the title strip of the maximized window on the primary monitor, if one is maximized and in front.
pub fn maximized_color() -> Option<[u8; 3]> {
    let _px = PhysicalPixels::enter();
    let h = front_window()?;
    let monitor = sys::monitor_of(h);
    if !fills(h) || monitor != sys::primary() {
        return None;
    }
    let (_, work) = sys::monitor_rects(monitor)?;
    let width = work.right - work.left;
    let points = [30, 50, 70].map(|percent| (work.left + width * percent / 100, work.top + 6));

    let dc = unsafe { GetDC(None) };
    if dc.is_invalid() {
        return None;
    }
    let read = points.map(|(x, y)| unsafe { GetPixel(dc, x, y) }.0);
    unsafe { ReleaseDC(None, dc) };
    median(&read.into_iter().filter(|&c| c != CLR_INVALID).map(rgb).collect::<Vec<_>>())
}

/// COLORREF is 0x00BBGGRR.
fn rgb(c: u32) -> [u8; 3] {
    [c as u8, (c >> 8) as u8, (c >> 16) as u8]
}

/// The colour with the middle brightness: a colour that is really there, and one icon or letter under a point
/// does not count.
fn median(colors: &[[u8; 3]]) -> Option<[u8; 3]> {
    let mut sorted = colors.to_vec();
    sorted.sort_by_key(|c| c[0] as u32 * 299 + c[1] as u32 * 587 + c[2] as u32 * 114);
    sorted.get(sorted.len() / 2).copied()
}

/// True when the front window covers its whole monitor (game, full-screen video) and is not the desktop or ours.
pub fn fullscreen_in_front() -> bool {
    let _px = PhysicalPixels::enter();
    let Some(h) = front_window() else { return false };
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(h, &mut rect) }.is_err() {
        return false;
    }
    let Some((monitor, work)) = sys::monitor_rects(sys::monitor_of(h)) else { return false };
    let style = unsafe { GetWindowLongPtrW(h, GWL_STYLE) } as u32;
    let framed = unsafe { IsZoomed(h) }.as_bool() && style & WS_CAPTION.0 == WS_CAPTION.0;
    is_fullscreen(rect, monitor, work, framed)
}

/// `framed`: maximized with a normal title bar. Such a window sticks out of the work area by its border,
/// so with nothing reserved on the screen it covers the monitor too without being full screen.
fn is_fullscreen(window: RECT, monitor: RECT, work: RECT, framed: bool) -> bool {
    const BORDER: i32 = 24;
    let covers = window.left <= monitor.left
        && window.top <= monitor.top
        && window.right >= monitor.right
        && window.bottom >= monitor.bottom;
    let just_maximized = framed && window.top >= work.top - BORDER && window.bottom <= work.bottom + BORDER;
    covers && !just_maximized
}

/// Primary monitor rectangle and its scale factor (1.0 = 96 dpi).
pub fn primary_monitor() -> (Rect, f64) {
    let _px = PhysicalPixels::enter();
    let monitor = sys::primary();
    let r = sys::monitor_rects(monitor).map(|(whole, _)| whole).unwrap_or_default();
    let (mut x, mut y) = (0u32, 0u32);
    let known = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) }.is_ok() && x > 0;
    let scale = if known { x as f64 / 96.0 } else { 1.0 };
    (Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }, scale)
}
/// Cursor position in physical pixels.
pub fn cursor() -> (i32, i32) {
    let _px = PhysicalPixels::enter();
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}
/// Path of the current wallpaper picture, if there is one.
pub fn wallpaper_path() -> Option<String> {
    let mut buf = [0u16; 1024];
    let size = buf.len() as u32;
    unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, size, Some(buf.as_mut_ptr().cast()), Default::default()) }
        .ok()?;
    let path = sys::from_wide(&buf);
    if path.is_empty() {
        return None; // a plain colour
    }
    if Path::new(&path).is_file() {
        return Some(path);
    }
    // The original was moved or deleted; Windows keeps its own copy of what it shows.
    let copy = Path::new(&std::env::var_os("APPDATA")?).join("Microsoft\\Windows\\Themes\\TranscodedWallpaper");
    copy.is_file().then(|| copy.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    #[test]
    fn listed_windows_are_real() {
        let me = std::process::id();
        for w in list_windows() {
            assert!(!w.title.is_empty() && !w.app_name.is_empty());
            assert_ne!(sys::window_ids(sys::hwnd(w.hwnd)).0, me);
            assert!(!SHELL_CLASSES.contains(&sys::class_name(sys::hwnd(w.hwnd)).as_str()));
        }
    }

    #[test]
    fn of_our_own_windows_only_the_finder_and_the_settings_count() {
        let none = String::new;
        assert_eq!(Own::of("Finder", none), Some(Own::Finder));
        assert_eq!(Own::of("Downloads", || FINDER_ID.into()), Some(Own::Finder), "it carries the name of its folder");
        for title in ["Mac_into_pc settings", "System Settings"] {
            assert_eq!(Own::of(title, none), Some(Own::Settings));
        }
        for title in ["Mac_into_pc menu bar", "Mac_into_pc dock", "Mac_into_pc panel", "Mac_into_pc search", "Mac_into_pc launchpad",
            "Mac_into_pc apps", "Mac_into_pc notification", "Quick look", "Mac_into_pc wallpaper", "", "finder"] {
            assert_eq!(Own::of(title, none), None, "{title}");
        }
        assert_eq!((own_window(0), own_windows()), (None, vec![]));
    }

    #[test]
    fn our_app_windows_stand_under_the_icons_of_the_mac() {
        let (title, aumid, name, target) = Own::Finder.describe("Downloads".into());
        assert_eq!((title.as_str(), aumid, name, target), ("Downloads", "MacIntoPc.Finder", "Finder", "C:\\Windows\\explorer.exe"));
        let (title, _, name, target) = Own::Settings.describe("Mac_into_pc settings".into());
        assert_eq!((title.as_str(), name), ("System Settings", "System Settings"));
        assert!(target.starts_with("shell:AppsFolder\\windows.immersivecontrolpanel"));
    }

    #[test]
    fn styles_tell_a_window_from_a_bar() {
        let (tool, quiet, app) = (WS_EX_TOOLWINDOW.0, WS_EX_NOACTIVATE.0, WS_EX_APPWINDOW.0);
        assert!(has_button(0, || false) && has_button(app, || true) && has_button(app | tool, || false));
        assert!(!has_button(tool | quiet, || false), "our bars and the banner");
        assert!(!has_button(0, || true), "a dialog belongs to its window");
        assert!(!has_button(app | WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0, || false));
    }

    #[test]
    fn dead_windows_are_refused() {
        // 0 is never a window, so nothing on the desktop is touched.
        assert!(!sys::is_window(sys::hwnd(0)));
        assert!(!minimize_window(0) && !close_window(0));
    }

    #[test]
    fn empty_launches_are_refused() {
        assert!(launch("  ", None).is_err());
        assert!(launch("a\0b", None).is_err());
    }

    #[test]
    fn primary_monitor_is_sane() {
        let (r, scale) = primary_monitor();
        assert!(r.w > 0 && r.h > 0 && scale >= 1.0, "{r:?} {scale}");
    }

    #[test]
    fn fullscreen_rule() {
        let monitor = r(0, 0, 1920, 1080);
        let with_taskbar = r(0, 0, 1920, 1032);
        // A game or a video.
        assert!(is_fullscreen(monitor, monitor, with_taskbar, false));
        // Normal maximized window, with and without reserved space.
        assert!(!is_fullscreen(r(-8, -8, 1928, 1040), monitor, with_taskbar, true));
        assert!(!is_fullscreen(r(-8, -8, 1928, 1088), monitor, monitor, true));
        // An ordinary window.
        assert!(!is_fullscreen(r(100, 100, 800, 600), monitor, with_taskbar, false));
    }

    #[test]
    fn median_ignores_one_odd_pixel() {
        let grey = [30, 30, 30];
        assert_eq!(median(&[grey, [255, 255, 255], grey]), Some(grey));
        assert_eq!(median(&[]), None);
        assert_eq!(rgb(0x00332211), [0x11, 0x22, 0x33]);
    }

    // ---------- the desktop and back, with real windows on a desktop that nobody sees ----------
    use windows::Win32::UI::WindowsAndMessaging::*;

    /// A program with one window, in a process of its own. It ends with the test.
    struct Program { child: std::process::Child, h: HWND }
    impl Drop for Program { fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); } }
    impl Program {
        /// how: "helper" (no taskbar button, always on top), "island" (floats, the mouse goes through), "normal", "maximized", "minimized", "slow" (100 ms for each change), "dialog" (with one open), "deaf" (it hangs).
        fn start(desk: &str, name: &str, how: &str) -> Program {
            let me = std::env::current_exe().expect("the test itself");
            let child = std::process::Command::new(me).args(["--exact", "windows_list::tests::part_program", "--ignored"]).stdout(std::process::Stdio::null())
                .env("VT_PROGRAM", format!("{desk}|{name}|{how}")).spawn().expect("a program");
            let mut h = HWND::default();
            assert!((0..500).any(|_| { sleep(Duration::from_millis(10)); h = top_level().into_iter().find(|&w| title_of(w) == name && unsafe { IsWindowVisible(w) }.as_bool()).unwrap_or_default(); !h.is_invalid() }), "{name} has a window");
            sleep(Duration::from_millis(60));
            Program { child, h }
        }
        /// Its place, and whether it is minimized or maximized.
        fn state(&self) -> (i32, i32, i32, i32, bool, bool) {
            let mut r = RECT::default();
            unsafe { GetWindowRect(self.h, &mut r) }.expect("a place");
            (r.left, r.top, r.right, r.bottom, is_iconic(self.h), unsafe { IsZoomed(self.h) }.as_bool())
        }
    }
    unsafe extern "system" fn slow(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> windows::Win32::Foundation::LRESULT {
        if msg == WM_SIZE { sleep(Duration::from_millis(100)); }
        unsafe { DefWindowProcW(h, msg, wp, lp) }
    }
    unsafe extern "system" fn quick(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> windows::Win32::Foundation::LRESULT { unsafe { DefWindowProcW(h, msg, wp, lp) } }

    #[test]
    #[ignore = "a part of another test"]
    fn part_program() {
        let Ok(told) = std::env::var("VT_PROGRAM") else { return };
        let told: Vec<&str> = told.split('|').collect();
        crate::caps::tests::unseen_desk(Some(told[0]));
        let n = (told[1].bytes().map(i32::from).sum::<i32>() % 7) * 30;
        std::thread::spawn(|| { sleep(Duration::from_secs(60)); std::process::exit(0) });
        unsafe {
            for (class, f) in [(w!("MacIntoPcTestSlow"), slow as unsafe extern "system" fn(_, _, _, _) -> _), (w!("MacIntoPcTestQuick"), quick)] {
                RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(f), lpszClassName: class, ..Default::default() });
            }
            let (class, title) = (if told[2] == "slow" { w!("MacIntoPcTestSlow") } else { w!("MacIntoPcTestQuick") }, sys::wide(told[1]));
            let (ex, style) = match told[2] {
                "helper" => (WS_EX_TOOLWINDOW | WS_EX_TOPMOST, WS_POPUP),
                "island" => (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_APPWINDOW, WS_CAPTION | WS_SYSMENU),
                _ => (WINDOW_EX_STYLE(0), WS_OVERLAPPEDWINDOW),
            };
            let h = CreateWindowExW(ex, class, PCWSTR(title.as_ptr()), style, 100 + n, 100 + n, 600 + n, 400 + n, None, None, None, None).expect("a window");
            let _ = ShowWindow(h, match told[2] { "maximized" => SW_SHOWMAXIMIZED, "minimized" => SW_SHOWMINIMIZED, _ => SW_SHOWNORMAL });
            if told[2] == "dialog" {
                let d = CreateWindowExW(WS_EX_DLGMODALFRAME, w!("MacIntoPcTestQuick"), w!("Save?"), WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_VISIBLE, 200, 200, 300, 150, Some(h), None, None, None).expect("a dialog");
                let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(h, false);
                let _ = SetForegroundWindow(d);
            }
            let mut m = MSG::default();
            if told[2] == "deaf" { while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&m); } loop { sleep(Duration::from_secs(1)); } }
            while GetMessageW(&mut m, None, 0, 0).as_bool() { DispatchMessageW(&m); }
        }
    }

    #[test]
    fn the_desktop_is_shown_and_everything_comes_back_as_it_was() {
        let desk = crate::caps::tests::unseen_desk(None);
        let new = |name: &str, how: &str| Program::start(&desk, name, how);
        // From behind to the front.
        let (by_hand, back, large, late, front) = (new("Minimized before", "minimized"), new("Behind", "slow"), new("Maximized", "maximized"), new("Slow", "slow"), new("In front", "dialog"));
        let dialog = || unsafe { GetWindow(front.h, GW_ENABLEDPOPUP) }.unwrap_or_default();
        let all = [&by_hand, &back, &large, &late, &front];
        let states = |of: &[&Program]| of.iter().map(|p| p.state()).collect::<Vec<_>>();
        let up = || app_windows().collect::<Vec<_>>();
        let was = states(&all);
        assert_eq!(up(), [front.h, late.h, large.h, back.h]);
        assert!(was[0].4 && was[2].5 && unsafe { IsWindowVisible(dialog()) }.as_bool(), "{was:?}");
        for round in 0..3 {
            show_desktop();
            assert_eq!(up(), [], "round {round}: all are down");
            assert!(has_put_down());
            assert!(!unsafe { IsWindowVisible(dialog()) }.as_bool(), "the dialog went with its window");
            show_desktop();
            assert_eq!((up(), states(&all)), (vec![front.h, late.h, large.h, back.h], was.clone()), "round {round}: as before");
            assert!(unsafe { IsWindowVisible(dialog()) }.as_bool() && top_level().iter().position(|&h| h == dialog()) < top_level().iter().position(|&h| h == front.h));
            assert!(!has_put_down());
            let now = unsafe { GetForegroundWindow() };
            assert!(now.is_invalid() || root_owner(now) == front.h, "nobody else has the keys: {}", title_of(now));
        }
        // Something is opened over the desktop: it goes too, and then all come back, the new one in front.
        show_desktop();
        let fresh = new("New", "normal");
        assert_eq!(up(), [fresh.h]);
        show_desktop();
        assert_eq!(up(), []);
        show_desktop();
        assert_eq!((up(), states(&all)), (vec![fresh.h, front.h, late.h, large.h, back.h], was.clone()));
        // The user takes one back by himself and puts it down again: from then on that is his own matter.
        show_desktop();
        for (how, iconic) in [(SW_RESTORE, false), (SW_MINIMIZE, true)] {
            let _ = unsafe { ShowWindowAsync(large.h, how) };
            assert!(within(1000, || is_iconic(large.h) == iconic));
            came_up(large.h);
        }
        show_desktop();
        assert_eq!(up(), [fresh.h, front.h, late.h, back.h], "the others only");
        let _ = unsafe { ShowWindowAsync(large.h, SW_RESTORE) };
        assert!(within(1000, || !is_iconic(large.h)) && states(&[&large])[0].5);
        // A program that hangs, or has more rights: it stays, and the others come back all the same.
        let deaf = new("Hangs", "deaf");
        let before = up();
        show_desktop();
        assert_eq!(up(), [deaf.h]);
        show_desktop();
        let after = up();
        assert_eq!(after.iter().filter(|&&h| h != deaf.h).collect::<Vec<_>>(), before.iter().filter(|&&h| h != deaf.h).collect::<Vec<_>>());
        assert_eq!(after.len(), 6);
        list(&DOWN).clear();
    }

    /// What Explorer does for Win+D: it asks every window, whether it has a taskbar button or not.
    #[test]
    fn when_explorer_puts_everything_down_bars_and_helpers_stay() {
        let desk = crate::caps::tests::unseen_desk(None);
        let (app, overlay, lone) = (Program::start(&desk, "An app", "normal"), Program::start(&desk, "Overlay", "helper"), Program::start(&desk, "Lone", "helper"));
        let island = Program::start(&desk, "Island", "island");
        let down = |h: HWND| unsafe { ShowWindowAsync(h, SW_SHOWMINNOACTIVE) };
        // Without us: this is the small bar at the lower edge.
        let _ = down(lone.h);
        assert!(within(1000, || is_iconic(lone.h)));
        let bar = lone.state();
        assert!(bar.0 >= 0 && bar.1 >= 0 && bar.3 - bar.1 < 100, "on the screen, and small: {bar:?}");
        sleep(Duration::from_millis(300));
        assert!(is_iconic(lone.h), "one alone is the matter of its program");
        let (tell, told) = std::sync::mpsc::channel();
        let joins = desk.clone();
        std::thread::spawn(move || unsafe {
            crate::caps::tests::unseen_desk(Some(&joins));
            crate::upright::stay_up();
            let new = |ex, style| CreateWindowExW(ex, w!("STATIC"), w!("ours"), style, 10, 10, 200, 40, None, None, None, None).expect("a window of ours");
            let (dock, finder) = (new(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, WS_POPUP | WS_VISIBLE), new(WINDOW_EX_STYLE(0), WS_OVERLAPPEDWINDOW | WS_VISIBLE));
            tell.send([sys::raw(dock), sys::raw(finder)]).expect("the test waits");
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() { DispatchMessageW(&m); }
        });
        let [dock, finder] = told.recv_timeout(Duration::from_secs(5)).expect("two windows").map(sys::hwnd);
        let was = (overlay.state(), island.state());
        assert!(!crate::upright::is_by_explorer());
        for round in 0..3 {
            for h in [app.h, overlay.h, island.h, dock, finder] { let _ = down(h); }
            assert!(within(1000, || is_iconic(app.h) && is_iconic(finder)), "round {round}: what has a button goes down");
            assert!(within(1400, || (overlay.state(), island.state()) == was && !is_iconic(lone.h)), "round {round}: up again {:?} {:?}", overlay.state(), island.state());
            assert!(within(1400, || !is_iconic(dock) && crate::upright::is_by_explorer()), "round {round}: the Dock");
            assert!(is_iconic(app.h) && is_iconic(finder));
            for h in [app.h, finder] { let _ = unsafe { ShowWindowAsync(h, SW_RESTORE) }; }
            assert!(within(1000, || !is_iconic(app.h) && !is_iconic(finder)));
            came_up(overlay.h);
            came_up(island.h);
            assert!(crate::upright::is_by_explorer(), "a helper says nothing");
            came_up(app.h);
            assert!(!crate::upright::is_by_explorer());
            sleep(Duration::from_millis(1500)); // it has stopped looking
        }
    }

    #[test]
    fn descriptions_come_from_the_exe() {
        let explorer = format!("{}\\explorer.exe", std::env::var("SystemRoot").unwrap_or_default());
        assert!(file_description(&explorer).is_some());
        assert_eq!(file_description("C:\\no\\such.exe"), None);
        assert_eq!(friendly_name("C:\\no\\such.exe", "C:\\no\\such.exe", "t"), "such");
    }
}
