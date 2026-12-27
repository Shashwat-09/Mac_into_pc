//! What File, Edit, View, Go and Window in the menu bar do: they press the usual keys in the app in front, or move its window.
//! Our own Finder is told in words (`TOLD`) instead. Only words that stand here do anything. No key is sent before the app has
//! the focus again, and never to a bar or a popup of ours.
//! Below: the questions we ask (`ask`), what "About This PC" knows, and what "Force Quit" may end.
use crate::{backdrop::{self, Glass}, commands::{self, run}, dock, finder, island::exe_of, settings::{DockHide, Skin}, state::{self, lock, AppState}, tile, windows_ui::{self, px}};
use serde::Serialize;
use std::{collections::HashMap, path::PathBuf, sync::{Condvar, LazyLock, Mutex, OnceLock, TryLockError}, thread::sleep, time::{Duration, Instant}};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use vt_win::{Rect, WindowInfo, FINDER_ID};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, RECT, WAIT_OBJECT_0};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{IsProcessCritical, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Debug, Clone, Copy, PartialEq)]
/// `Files`: keys that mean something else, or something bad, anywhere but in a file window of Explorer.
/// `Tell` and `Full` are only for a window of our Finder.
enum Act { Keys(&'static [VIRTUAL_KEY]), Files(&'static [VIRTUAL_KEY]), Tell(&'static str), Full, Close, Minimize, Zoom, Place(Spot), Previous, Arrange(&'static [Spot]), BringAll, ShowDesktop }

/// Where the Window menu puts a window.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Spot { Fill, Center, Left, Right, Top, Bottom, TopLeft, TopRight, BottomLeft, BottomRight }

/// What our Finder understands without a key being pressed: `finder-do` in CONTRACT.md.
const TOLD: [&str; 27] = ["open", "new-tab", "close-tab", "new-folder", "get-info", "to-bin", "as-icons", "as-list", "as-columns", "as-gallery", "back", "forward", "up",
    "find", "undo", "copy", "cut", "paste", "select-all", "duplicate", "rename", "preview", "sidebar", "hidden", "path-bar", "status-bar", "preview-pane"];

const PUBLIC: &str = "shell:Public";
/// The words of the menu Go, and what Explorer calls them. "window" is a new window.
fn place(word: &str) -> Option<&'static str> {
    Some(match word {
        "window" => "explorer.exe",
        "recents" => "shell:Recent",
        "documents" => "shell:Personal",
        "desktop" => "shell:Desktop",
        "downloads" => "shell:Downloads",
        "home" => "shell:Profile",
        "computer" => "shell:MyComputerFolder",
        "network" => "shell:NetworkPlacesFolder",
        "shared" => PUBLIC,
        "applications" => "shell:AppsFolder",
        "trash" => "shell:RecycleBinFolder",
        _ => return None,
    })
}

fn act(what: &str) -> Option<Act> {
    const C: VIRTUAL_KEY = VK_CONTROL;
    const S: VIRTUAL_KEY = VK_SHIFT;
    const A: VIRTUAL_KEY = VK_MENU;
    Some(Act::Keys(match what {
        "new-window" => &[C, VK_N],
        "new-tab" => &[C, VK_T],
        "open" => &[C, VK_O],
        "save" => &[C, VK_S],
        "save-as" => &[C, S, VK_S],
        "print" => &[C, VK_P],
        "undo" => &[C, VK_Z],
        "redo" => &[C, VK_Y],
        "cut" => &[C, VK_X],
        "copy" => &[C, VK_C],
        "paste" => &[C, VK_V],
        "select-all" => &[C, VK_A],
        "find" => &[C, VK_F],
        "emoji" => &[VK_LWIN, VK_OEM_PERIOD],
        "zoom-in" => &[C, VK_OEM_PLUS],
        "zoom-out" => &[C, VK_OEM_MINUS],
        "actual-size" => &[C, VK_0],
        "reload" => &[VK_F5],
        "full-screen" => &[VK_F11],
        "settings" => &[C, VK_OEM_COMMA],
        "as-icons" => return Some(Act::Files(&[C, S, VK_2])),
        "as-list" => return Some(Act::Files(&[C, S, VK_6])),
        "as-columns" => return Some(Act::Files(&[C, S, VK_5])),
        "new-folder" => return Some(Act::Files(&[C, S, VK_N])),
        "get-info" => return Some(Act::Files(&[A, VK_RETURN])),
        "to-bin" => return Some(Act::Files(&[VK_DELETE])),
        "preview" => &[A, VK_P],
        "back" => &[A, VK_LEFT],
        "forward" => &[A, VK_RIGHT],
        "up" => &[A, VK_UP],
        "close-window" => return Some(Act::Close),
        "minimize" => return Some(Act::Minimize),
        "zoom" => return Some(Act::Zoom),
        "fill" => return Some(Act::Place(Spot::Fill)),
        "center" => return Some(Act::Place(Spot::Center)),
        "left-side" => return Some(Act::Place(Spot::Left)),
        "right-side" => return Some(Act::Place(Spot::Right)),
        "top-side" => return Some(Act::Place(Spot::Top)),
        "bottom-side" => return Some(Act::Place(Spot::Bottom)),
        "top-left" => return Some(Act::Place(Spot::TopLeft)),
        "top-right" => return Some(Act::Place(Spot::TopRight)),
        "bottom-left" => return Some(Act::Place(Spot::BottomLeft)),
        "bottom-right" => return Some(Act::Place(Spot::BottomRight)),
        // This window and the next ones behind it.
        "left-right" => return Some(Act::Arrange(&[Spot::Left, Spot::Right])),
        "right-left" => return Some(Act::Arrange(&[Spot::Right, Spot::Left])),
        "top-bottom" => return Some(Act::Arrange(&[Spot::Top, Spot::Bottom])),
        "left-quarters" => return Some(Act::Arrange(&[Spot::Left, Spot::TopRight, Spot::BottomRight])),
        "quarters" => return Some(Act::Arrange(&[Spot::TopLeft, Spot::TopRight, Spot::BottomLeft, Spot::BottomRight])),
        "previous-size" => return Some(Act::Previous),
        "bring-all" => return Some(Act::BringAll),
        "show-desktop" => return Some(Act::ShowDesktop),
        "fill-screen" => return Some(Act::Full),
        _ => return None,
    }))
}

/// `save`, or `save:1234` from a menu that was built for the window 1234. `tell:rename:1234` is for our Finder.
fn parse(what: &str) -> Option<(Act, Option<i64>)> {
    let (told, what) = what.strip_prefix("tell:").map_or((false, what), |rest| (true, rest));
    let act = |word: &str| if told { TOLD.into_iter().find(|w| *w == word).map(Act::Tell) } else { act(word) };
    match what.split_once(':') {
        None => Some((act(what)?, None)),
        Some((word, hwnd)) => Some((act(word)?, Some(hwnd.parse().ok()?))),
    }
}

/// Left and right inside a menu: the menu bar opens the neighbour, because only it knows where that is.
fn step(what: &str) -> Option<i32> { match what { "next" => Some(1), "previous" => Some(-1), _ => None } }

#[tauri::command]
pub async fn menu_do(app: AppHandle, window: WebviewWindow, what: String) -> Result<(), String> {
    if window.label() != "panel" { return Err("Only the menus can do that.".into()); }
    if let Some(step) = step(&what) {
        let _ = app.emit("menu-neighbour", serde_json::json!({ "step": step }));
        return Ok(());
    }
    run(move || order(&app, &what)).await
}

/// What a line of a menu does: "go:documents", "to:C:\\Projects", "save:1234", "tell:rename:1234". From a worker thread; also for the menus
/// that are drawn without a page.
pub fn order(app: &AppHandle, what: &str) -> Result<(), String> {
    if let Some(word) = what.strip_prefix("go:") {
        let target = place(word).ok_or("There is no such place.")?;
        return alone(|| go(app, target));
    }
    if let Some(typed) = what.strip_prefix("to:") { return alone(|| go_to(app, typed)); }
    let (act, built_for) = parse(what).ok_or("There is no such command.")?;
    alone(|| perform(app, act, built_for))
}

/// For the tests of the menus that are drawn here: `order` and `ask_for` know this.
#[cfg(test)]
pub fn knows(what: &str) -> bool { what.strip_prefix("go:").map_or_else(|| what.starts_with("to:") || parse(what).is_some(), |w| place(w).is_some()) }
#[cfg(test)]
pub fn asks(what: &str) -> bool { question(what).is_some() }

static ONE: Mutex<()> = Mutex::new(());

fn alone(f: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    let _one = match ONE.try_lock() {
        Err(TryLockError::WouldBlock) => return Err("The last command is still on its way.".into()),
        Ok(g) => g,
        Err(TryLockError::Poisoned(g)) => g.into_inner(),
    };
    f()
}

/// The app in front, as long as its window is still there.
fn front(app: &AppHandle) -> Option<WindowInfo> { lock(&app.state::<AppState>().front).clone().filter(|w| there(handle(w))) }
fn is_our_finder(w: &WindowInfo) -> bool { w.aumid == FINDER_ID }

/// To a folder: in the window of our Finder in front, as on the Mac, else in a new one, else with Explorer.
fn go(app: &AppHandle, target: &str) -> Result<(), String> {
    let public = (target == PUBLIC).then(|| dock::known_folder(&windows::Win32::UI::Shell::FOLDERID_Public)).flatten().map(|p| p.to_string_lossy().into_owned());
    let target = public.as_deref().unwrap_or(target);
    let Some(path) = commands::our_folder(app, target, None) else { return commands::open_target(app, target, None) };
    if let Some(w) = front(app).filter(|w| is_our_finder(w) && !path.is_empty()) {
        windows_ui::hide(app, "panel");
        if to_front(&w) && finder::tell(app, &format!("go:{path}")) { return Ok(()); }
        let done = commands::open_folder(app, &path);
        if let Err(e) = &done { let _ = app.emit("menu-failed", e); } // the menu is closed by now
        return done;
    }
    commands::open_folder(app, &path)
}

/// A path as people type it: in quotes, or from the home folder with ~.
fn typed_path(typed: &str, home: Option<PathBuf>) -> Option<PathBuf> {
    let typed = typed.trim().trim_matches('"').replace('/', "\\");
    let path = match typed.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('\\') => home?.join(rest.trim_start_matches('\\')),
        _ => PathBuf::from(typed),
    };
    (path.is_absolute() && path.exists()).then_some(path)
}

fn not_there(typed: &str) -> &'static str {
    let typed = typed.trim().trim_matches('"').replace('/', "\\");
    if typed.starts_with("\\\\") { "That server or folder did not answer." } else { "There is no folder with that name." }
}

fn go_to(app: &AppHandle, typed: &str) -> Result<(), String> {
    let home = dock::known_folder(&windows::Win32::UI::Shell::FOLDERID_Profile);
    let path = typed_path(typed, home).ok_or(not_there(typed))?;
    let text = path.to_string_lossy();
    if path.is_dir() { go(app, &text) } else { commands::show_file(app, &text) }
}

fn perform(app: &AppHandle, act: Act, built_for: Option<i64>) -> Result<(), String> {
    let st = app.state::<AppState>();
    // Our own Finder may be told what to do even then: it is no part of the desktop.
    if st.safe && !matches!(act, Act::Tell(_) | Act::Full) { return Err(SAFE.into()); }
    let front = front(app);
    if act != Act::ShowDesktop {
        let w = front.as_ref().ok_or("There is no app in front.")?;
        if !same_window(built_for, w.hwnd) { return Err(OTHER.into()); }
        if matches!(act, Act::Tell(_) | Act::Full) && !is_our_finder(w) { return Err(NOT_FINDER.into()); }
        if out_of_reach(elevated(std::process::id()), || elevated(pid(handle(w)))) { return Err(ADMIN.into()); }
    }
    // A key still down (Enter on the row, or Ctrl) would go to the app as well.
    if matches!(act, Act::Keys(_) | Act::Files(_)) && !within(400, hands_off) { return Err(HANDS.into()); }
    windows_ui::hide(app, "panel");
    let done = match front {
        Some(w) if act != Act::ShowDesktop => on_window(app, &w, act),
        _ => { vt_win::show_desktop(); Ok(()) }
    };
    // The menu is closed by now: the menu bar says it.
    if let Err(e) = &done { let _ = app.emit("menu-failed", e); }
    done
}

/// From the panel at the green button: the same orders, for a window that need not be in front.
pub fn for_window(app: &AppHandle, hwnd: i64, what: &str) -> Result<(), String> {
    let done = alone(|| {
        let act = act(what).filter(|a| matches!(a, Act::Place(_) | Act::Arrange(_) | Act::Previous) || what == "full-screen").ok_or("There is no such command.")?;
        if app.state::<AppState>().safe { return Err(SAFE.into()); }
        let w = vt_win::list_windows().into_iter().find(|w| w.hwnd == hwnd).ok_or("That window is not there any more.")?;
        if out_of_reach(elevated(std::process::id()), || elevated(pid(handle(&w)))) { return Err(ADMIN.into()); }
        if matches!(act, Act::Keys(_)) && !within(400, hands_off) { return Err(HANDS.into()); }
        // The Finder and the settings: F11 means nothing to them.
        on_window(app, &w, if what == "full-screen" && ours(handle(&w)) { Act::Full } else { act })
    });
    if let Err(e) = &done { let _ = app.emit("menu-failed", e); } // the panel is closed by now
    done
}

fn handle(w: &WindowInfo) -> HWND { HWND(w.hwnd as _) }
fn pid(h: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid
}
fn ours(h: HWND) -> bool { pid(h) == std::process::id() }
/// Of our own windows only the Finder and the settings are apps; keys never go to a bar or a popup.
fn there(h: HWND) -> bool { (!ours(h) || vt_win::own_window(h.0 as i64).is_some()) && unsafe { IsWindow(Some(h)).as_bool() && IsWindowVisible(h).as_bool() } }

fn within(ms: u64, mut ok: impl FnMut() -> bool) -> bool {
    let until = Instant::now() + Duration::from_millis(ms);
    loop {
        if ok() { return true; }
        if Instant::now() >= until { return false; }
        sleep(Duration::from_millis(10));
    }
}

fn hands_off() -> bool {
    [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN, VK_RETURN, VK_SPACE].iter().all(|k| unsafe { GetAsyncKeyState(k.0 as i32) } >= 0)
}

// ---------- when not to press ----------
const SAFE: &str = "This does nothing in a safe run.";
const ADMIN: &str = "This app runs as administrator, so Mac_into_pc cannot control it.";
const OTHER: &str = "Another window came to the front, so nothing was done.";
const HANDS: &str = "Let go of all keys and try again.";
const NOT_FINDER: &str = "This works only in a window of the Finder.";
const NOT_FRONT: &str = "The app did not come to the front, so nothing was done.";

fn same_window(built_for: Option<i64>, front: i64) -> bool { built_for.is_none_or(|h| h == front) }

/// Windows takes no keys and no orders from us to a program with more rights, and does not say so.
fn out_of_reach(we: Option<bool>, they: impl FnOnce() -> Option<bool>) -> bool { we != Some(true) && they() != Some(false) }

/// None: Windows does not say, which it does for our own programs.
fn elevated(pid: u32) -> Option<bool> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut token = HANDLE::default();
        let opened = OpenProcessToken(process, TOKEN_QUERY, &mut token);
        let _ = CloseHandle(process);
        opened.ok()?;
        let (mut e, mut n) = (TOKEN_ELEVATION::default(), 0);
        let read = GetTokenInformation(token, TokenElevation, Some((&raw mut e).cast()), size_of::<TOKEN_ELEVATION>() as u32, &mut n);
        let _ = CloseHandle(token);
        read.ok()?;
        Some(e.TokenIsElevated != 0)
    }
}

/// What is true in the moment before the keys go out.
struct Moment { in_front: bool, exe: String, class: String, hands_off: bool }

fn refusal(files: bool, m: &Moment) -> Option<&'static str> {
    let explorer = m.exe.rsplit(['\\', '/']).next().is_some_and(|n| n.eq_ignore_ascii_case("explorer.exe")) && m.class == "CabinetWClass";
    if !m.in_front { return Some(NOT_FRONT); }
    if files && !explorer { return Some(NOT_FINDER); }
    if !m.hands_off { return Some(HANDS); } // Shift would turn Delete into a deletion for good
    None
}

fn class(h: HWND) -> String {
    let mut name = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut name) }.max(0) as usize;
    String::from_utf16_lossy(&name[..n])
}

/// The window, or a dialog that belongs to it, has the focus.
fn in_front(h: HWND) -> bool {
    let f = unsafe { GetForegroundWindow() };
    !f.is_invalid() && (f == h || unsafe { GetAncestor(f, GA_ROOTOWNER) == GetAncestor(h, GA_ROOTOWNER) })
}

fn to_front(w: &WindowInfo) -> bool { vt_win::focus_window(w.hwnd) | within(400, || in_front(handle(w))) }

/// Full screen and back, for a window of our own.
fn full(app: &AppHandle, h: HWND) -> Result<(), String> {
    let window = app.webview_windows().into_values().find(|w| windows_ui::hwnd(w) == Some(h)).ok_or(NOT_FINDER)?;
    window.is_fullscreen().and_then(|on| window.set_fullscreen(!on)).map_err(|e| state::plain(e.to_string(), "This window could not fill the screen."))
}

fn on_window(app: &AppHandle, w: &WindowInfo, act: Act) -> Result<(), String> {
    let h = handle(w);
    if act == Act::BringAll { raise_all(w); } // while the focus is still ours to give
    let back = to_front(w);
    let said = |ok: bool| if ok { Ok(()) } else { Err(String::from("That window did not respond.")) };
    match act {
        Act::Keys(keys) | Act::Files(keys) => {
            sleep(Duration::from_millis(30)); // the app gives the focus on to its text field
            let files = matches!(act, Act::Files(_));
            // For files the window itself, not a dialog over it.
            let f = unsafe { GetForegroundWindow() };
            let now = Moment { exe: if files { exe_of(f).unwrap_or_default() } else { String::new() }, class: class(f), in_front: back && in_front(h) && (!files || f == h), hands_off: hands_off() };
            match refusal(files, &now) { Some(no) => Err(no.into()), None => press(keys) }
        }
        Act::Tell(word) => if back && finder::tell(app, word) { Ok(()) } else { Err(NOT_FRONT.into()) },
        Act::Full => full(app, h),
        Act::Close => said(vt_win::close_window(w.hwnd)),
        Act::Minimize => said(vt_win::minimize_window(w.hwnd)),
        Act::BringAll => said(back),
        Act::Zoom => {
            if style(h) & WS_MAXIMIZEBOX.0 == 0 { return Err("This window does not change its size.".into()); }
            if vt_win::caps::zoomed(w.hwnd) { return said(vt_win::caps::home(w.hwnd)); } // large under a strip of ours: small again
            said(unsafe { ShowWindowAsync(h, if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }) }.as_bool())
        }
        Act::Place(spot) => put(h, spot, shelf(app)),
        Act::Previous => put_back(h),
        Act::Arrange(spots) => arrange(w, spots, shelf(app)),
        Act::ShowDesktop => Ok(()),
    }
}

fn style(h: HWND) -> u32 { unsafe { GetWindowLongPtrW(h, GWL_STYLE) as u32 } }

fn raise_all(front: &WindowInfo) {
    let same = |w: &WindowInfo| if front.target.is_empty() { w.app_name == front.app_name } else { w.target == front.target };
    // Back to front, so that they keep their order.
    for w in vt_win::list_windows().iter().rev().filter(|w| same(w) && !w.minimized && w.hwnd != front.hwnd) {
        let _ = unsafe { SetWindowPos(handle(w), Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) };
    }
}

// ---------- halves, quarters, fill, centre ----------
/// Css px between a placed window and the edges of the work area, and between two of them.
const GAP: f64 = 8.0;

/// Css px that a window needs free above it: 28 when it wears a title strip of ours (`vt_win::caps`), which lies on top of it.
fn top_extra(h: HWND) -> i32 { if vt_win::caps::measured(h.0 as i64).is_some_and(|m| m.marked) { 28 } else { 0 } }

/// Css px at the bottom of the main screen where the dock stands without keeping them free in Windows: it goes only for a maximized window.
/// One that always stands there is in the work area already, one that hides leaves its place to the windows.
/// And physical, where the dock ends: on a visible Windows taskbar, else at the edge of the screen. None before it was placed.
fn shelf(app: &AppHandle) -> (f64, Option<i32>) {
    let st = app.state::<AppState>();
    let p = lock(&st.mouse).bars[1].place;
    let s = lock(&st.settings);
    (if s.dock_hide == DockHide::Maximized { windows_ui::shelf(s.icon_size) } else { 0.0 }, (p.h > 0).then_some(p.y + p.h))
}
fn over_dock(work: Rect, floor: i32, dock: i32) -> Rect {
    Rect { h: ((work.y + work.h).min(floor - dock) - work.y).max(1), ..work }
}

/// What one sees of the window, physical. `work`: the work area of its monitor, `k`: the scale there, `now`: the window as it is,
/// `extra`: physical px that stay free above it. The gaps at two opposite edges are equal to the pixel; an odd one goes between.
fn spot_rect(work: Rect, k: f64, spot: Spot, now: Rect, extra: i32) -> Rect {
    use Spot::*;
    let g = (GAP * k).round() as i32;
    let (w, h) = ((work.w - 2 * g).max(1), (work.h - 2 * g).max(1));
    let (left, top) = (work.x + g, work.y + g);
    if spot == Center { // as large as it is; its title stays on the screen when it is larger than that
        return Rect { x: (work.x + (work.w - now.w) / 2).max(left), y: (work.y + (work.h - now.h - extra) / 2).max(top) + extra, ..now };
    }
    let (half_w, half_h) = (((w - g) / 2).max(1), ((h - g) / 2).max(1));
    let (x, w) = match spot {
        Left | TopLeft | BottomLeft => (left, half_w),
        Right | TopRight | BottomRight => (left + w - half_w, half_w),
        _ => (left, w),
    };
    let (y, h) = match spot {
        Top | TopLeft | TopRight => (top, half_h),
        Bottom | BottomLeft | BottomRight => (top + h - half_h, half_h),
        _ => (top, h),
    };
    Rect { x, y: y + extra, w, h: (h - extra).max(1) }
}
/// Where the window goes so that what one sees of it lies on `to`: Windows gives it an invisible border.
fn with_border(to: Rect, outer: Rect, seen: Rect) -> Rect {
    Rect { x: to.x - (seen.x - outer.x), y: to.y - (seen.y - outer.y), w: to.w + outer.w - seen.w, h: to.h + outer.h - seen.h }
}
fn rect(r: RECT) -> Rect { Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top } }

/// The size a window had before the menu placed it. It counts for as long as the window stays where the menu put it:
/// moved by hand, it has a new size of its own.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Kept { pid: u32, before: Rect, zoomed: bool, asked: Rect, got: Rect }
#[derive(Default)]
struct Past(HashMap<i64, Kept>);
fn near(a: Rect, b: Rect) -> bool { [a.x - b.x, a.y - b.y, a.w - b.w, a.h - b.h].iter().all(|d| d.abs() <= 2) }
impl Past {
    /// A number of Windows is used again for another window later on: then the program is another one.
    fn of(&self, hwnd: i64, pid: u32, now: Rect) -> Option<Kept> {
        self.0.get(&hwnd).copied().filter(|k| k.pid == pid && (near(now, k.asked) || near(now, k.got)))
    }
    /// From one half to the other: the size before the first of them is kept.
    fn placed(&mut self, hwnd: i64, pid: u32, now: Rect, zoomed: bool, asked: Rect, got: Rect) {
        let (before, zoomed) = self.of(hwnd, pid, now).filter(|_| !zoomed).map_or((now, zoomed), |k| (k.before, k.zoomed));
        self.0.insert(hwnd, Kept { pid, before, zoomed, asked, got });
    }
}
static PAST: LazyLock<Mutex<Past>> = LazyLock::new(Mutex::default);

const STUCK: &str = "This window could not be moved.";
const FIXED: &str = "This window does not change its size.";

fn outer(h: HWND) -> Result<Rect, String> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r) }.map_err(|_| STUCK)?;
    Ok(rect(r))
}
/// None of these waits for the program: a hung one keeps its place, and we go on.
fn move_to(h: HWND, to: Rect) -> Result<Rect, String> {
    unsafe { SetWindowPos(h, None, to.x, to.y, to.w, to.h, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) }.map_err(|_| STUCK)?;
    within(400, || outer(h).is_ok_and(|r| near(r, to)));
    outer(h) // some programs take only certain sizes
}

fn put(h: HWND, spot: Spot, (shelf, floor): (f64, Option<i32>)) -> Result<(), String> {
    if spot != Spot::Center && style(h) & WS_THICKFRAME.0 == 0 { return Err(FIXED.into()); }
    let large = unsafe { IsZoomed(h) }.as_bool();
    let zoomed = large || vt_win::caps::zoomed(h.0 as i64); // under a title strip of ours: then it is a normal window already
    if large {
        let _ = unsafe { ShowWindowAsync(h, SW_RESTORE) };
        if !within(400, || !unsafe { IsZoomed(h) }.as_bool()) { return Err(STUCK.into()); }
    } else if zoomed && !vt_win::caps::home(h.0 as i64) { // back to its small size first: that is what Return and the green button go to
        return Err(STUCK.into());
    }
    let now = outer(h)?;
    let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dpi, mut seen) = ((96, 96), RECT::default());
    let seen = unsafe {
        let m = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        if !GetMonitorInfoW(m, &mut monitor).as_bool() { return Err(STUCK.into()); }
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dpi.0, &mut dpi.1);
        let known = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut seen).cast(), size_of::<RECT>() as u32).is_ok();
        if known { rect(seen) } else { now }
    };
    let k = dpi.0 as f64 / 96.0;
    let extra = (top_extra(h) as f64 * k).round() as i32;
    let edge = monitor.rcMonitor.bottom;
    let (dock, floor) = if monitor.dwFlags & MONITORINFOF_PRIMARY != 0 { ((shelf * k).round() as i32, floor.unwrap_or(edge)) } else { (0, edge) };
    let work = over_dock(rect(monitor.rcWork), floor, dock);
    let asked = with_border(spot_rect(work, k, spot, seen, extra), now, seen);
    let got = move_to(h, asked)?;
    let mut past = state::lock(&PAST);
    past.0.retain(|hwnd, _| unsafe { IsWindow(Some(HWND(*hwnd as _))) }.as_bool());
    past.placed(h.0 as i64, pid(h), now, zoomed, asked, got);
    Ok(())
}

/// The window and the next ones behind it on the same screen, as many as there are places. With fewer windows places stay empty.
fn arrange(w: &WindowInfo, spots: &[Spot], shelf: (f64, Option<i32>)) -> Result<(), String> {
    let h = handle(w);
    let screen = |h: HWND| unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) };
    let we = elevated(std::process::id());
    let others: Vec<HWND> = vt_win::list_windows().iter().filter(|o| o.hwnd != w.hwnd && !o.minimized).map(handle)
        .filter(|o| screen(*o) == screen(h) && style(*o) & WS_THICKFRAME.0 != 0 && !out_of_reach(we, || elevated(pid(*o)))).take(spots.len() - 1).collect();
    put(h, spots[0], shelf)?;
    for (o, spot) in others.iter().zip(&spots[1..]) {
        if let Err(e) = put(*o, *spot, shelf) { state::log(&format!("a window beside it: {e}")); }
    }
    // Over whatever lay between them, the first one on top.
    for o in others.iter().rev().chain([&h]) { let _ = unsafe { SetWindowPos(*o, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) }; }
    Ok(())
}

fn put_back(h: HWND) -> Result<(), String> {
    let hwnd = h.0 as i64;
    let kept = if unsafe { IsZoomed(h) }.as_bool() { None } else { state::lock(&PAST).of(hwnd, pid(h), outer(h)?) };
    let Some(kept) = kept else {
        state::lock(&PAST).0.remove(&hwnd);
        return Err("There is no previous size for this window.".into());
    };
    move_to(h, kept.before)?;
    if kept.zoomed { let _ = unsafe { ShowWindowAsync(h, SW_MAXIMIZE) }; }
    state::lock(&PAST).0.remove(&hwnd);
    Ok(())
}

// ---------- keys ----------
/// Down in this order, up in the other.
fn strokes(keys: &[VIRTUAL_KEY]) -> Vec<(VIRTUAL_KEY, bool)> {
    keys.iter().map(|k| (*k, true)).chain(keys.iter().rev().map(|k| (*k, false))).collect()
}
fn input((key, down): (VIRTUAL_KEY, bool)) -> INPUT {
    let mut flags = if down { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP };
    if matches!(key, VK_LEFT | VK_RIGHT | VK_UP | VK_DELETE | VK_LWIN) { flags |= KEYEVENTF_EXTENDEDKEY; }
    let scan = unsafe { MapVirtualKeyW(key.0 as u32, MAPVK_VK_TO_VSC) } as u16;
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, wScan: scan, dwFlags: flags, ..Default::default() } } }
}
fn press(keys: &[VIRTUAL_KEY]) -> Result<(), String> {
    let all: Vec<INPUT> = strokes(keys).into_iter().map(input).collect();
    let sent = unsafe { SendInput(&all, size_of::<INPUT>() as i32) } as usize;
    if sent == all.len() { return Ok(()); }
    if sent > 0 { unsafe { SendInput(&all[keys.len()..], size_of::<INPUT>() as i32) }; } // no key may stay down
    Err("Windows did not let Mac_into_pc press the keys.".into())
}

// ---------- a sentence in the menu bar that nobody asked for ----------
static WORD: Mutex<Option<String>> = Mutex::new(None);
/// At the start the page may not be there yet: then it asks for it with `menu_word`.
pub fn bar_says(app: &AppHandle, text: &str) {
    *lock(&WORD) = Some(text.into());
    let _ = app.emit("menu-failed", text);
}
#[tauri::command]
pub fn menu_word() -> Option<String> { lock(&WORD).take() }

// ---------- questions, in a sheet in the middle of the screen (tile.html) ----------
const ALERT: &str = "alert";
/// Css px: the sheet, the room for its shadow in the window, and the most it may be high.
const SHEET: (f64, f64) = (260.0, 233.0);
const ROOM: (f64, f64, f64) = (40.0, 30.0, 60.0);
const TALLEST: f64 = 420.0;
/// A click or a key that was meant for something else must not be an answer.
const CALM: Duration = Duration::from_millis(500);

/// icon: a program or a picture for its sign, "trash", or "" for our own.
#[derive(Debug, Clone, Serialize)]
pub struct Question { id: u64, title: String, text: String, yes: String, icon: String, glass: Option<Glass>, x: f64, y: f64 }
struct Asked { question: Question, since: Instant, answer: Option<bool> }
static ASKED: Mutex<Option<Asked>> = Mutex::new(None);
static ANSWER: Condvar = Condvar::new();

fn answered(asked: &mut Option<Asked>, id: u64, yes: bool, now: Instant) -> bool {
    let Some(a) = asked.as_mut().filter(|a| a.question.id == id && a.answer.is_none()) else { return false };
    if now.duration_since(a.since) < CALM { return false; }
    a.answer = Some(yes);
    true
}
/// Where the sheet stands: in the middle, a fifth down, as on the Mac.
fn alert_place(m: Rect, k: f64, h: f64) -> Rect {
    let (w, h) = (px(SHEET.0, k), px(h.clamp(80.0, TALLEST), k));
    Rect { x: m.x + (m.w - w) / 2, y: (m.y + (m.h as f64 * 0.19).round() as i32).min(m.y + m.h - h).max(m.y), w, h }
}
fn alert_window(sheet: Rect, k: f64) -> Rect {
    let (side, above, under) = (px(ROOM.0, k), px(ROOM.1, k), px(ROOM.2, k));
    Rect { x: sheet.x - side, y: sheet.y - above, w: sheet.w + 2 * side, h: sheet.h + above + under }
}

/// Asks and waits for the answer. From a worker thread only. False: Cancel, Esc, closed, or another question is open already.
pub fn ask(app: &AppHandle, title: &str, text: &str, yes: &str, icon: &str) -> Result<bool, String> {
    static NEXT: Mutex<u64> = Mutex::new(0);
    let w = tile::window(app, ALERT)?;
    if lock(&ASKED).is_some() { let _ = windows_ui::come_up(&w); return Ok(false); }
    windows_ui::hide(app, "panel");
    if let Some(p) = app.get_webview_window("panel") { within(700, || !p.is_visible().unwrap_or(false)); backdrop::settle(); } // or the glass would show it
    let st = app.state::<AppState>();
    let (m, k) = *lock(&st.monitor);
    let place = alert_window(alert_place(m, k, SHEET.1), k);
    let around = alert_window(alert_place(m, k, TALLEST), k);
    let more = px(48.0, k);
    let look = Rect { x: around.x - more, y: around.y - more, w: around.w + 2 * more, h: around.h + 2 * more };
    let glass = if lock(&st.settings).skin == Skin::Solid { None } else { backdrop::take(app, ALERT, look, place, k) };
    let id = { let mut n = lock(&NEXT); *n += 1; *n };
    let question = Question { id, title: title.into(), text: text.into(), yes: yes.into(), icon: icon.into(), glass, x: ROOM.0, y: ROOM.1 };
    {
        let mut asked = lock(&ASKED);
        if asked.is_some() { return Ok(false); }
        *asked = Some(Asked { question: question.clone(), since: Instant::now(), answer: None });
    }
    windows_ui::place(&w, place);
    let _ = app.emit_to(ALERT, "alert-changed", Some(&question));
    let shown = windows_ui::come_up(&w);
    let mut asked = lock(&ASKED);
    while shown.is_ok() && asked.as_ref().is_some_and(|a| a.answer.is_none()) {
        asked = ANSWER.wait_timeout(asked, Duration::from_millis(250)).unwrap_or_else(|e| e.into_inner()).0;
        drop(asked); // the answer about the window comes from its thread, which may want this lock
        let closed = !w.is_visible().unwrap_or(false); // Alt+F4 hides it
        asked = lock(&ASKED);
        if closed { break; }
    }
    let yes = asked.take().and_then(|a| a.answer).unwrap_or(false);
    drop(asked);
    let _ = app.emit_to(ALERT, "alert-changed", None::<Question>);
    let _ = w.hide();
    backdrop::drop_shot(app, ALERT);
    shown.map(|()| yes)
}

#[tauri::command]
pub fn alert_state(window: WebviewWindow) -> Option<Question> { lock(&ASKED).as_ref().filter(|_| window.label() == ALERT).map(|a| a.question.clone()) }
#[tauri::command]
pub fn alert_answer(window: WebviewWindow, id: u64, yes: bool) {
    if window.label() == ALERT && answered(&mut lock(&ASKED), id, yes, Instant::now()) { ANSWER.notify_all(); }
}
/// The page says how high its sheet became.
#[tauri::command]
pub async fn alert_size(app: AppHandle, window: WebviewWindow, h: f64) {
    if window.label() != ALERT || !h.is_finite() { return; }
    let (m, k) = *lock(&app.state::<AppState>().monitor);
    windows_ui::place(&window, alert_window(alert_place(m, k, h), k));
}

/// Title, text, button and sign of what a menu may ask for.
fn question(what: &str) -> Option<[&'static str; 4]> {
    Some(match what {
        "restart" => ["Do you want to restart this PC now?", "Apps with unsaved work can stop it.", "Restart", ""],
        "shutdown" => ["Do you want to shut down this PC now?", "Apps with unsaved work can stop it.", "Shut Down", ""],
        "signout" => ["Do you want to log out now?", "All apps are closed. Apps with unsaved work can stop it.", "Log Out", ""],
        "quit" => ["Do you want to quit Mac_into_pc?", "The Windows taskbar comes back. Your files and apps stay as they are.", "Quit", ""],
        "empty-trash" => ["Do you want to empty the Trash?", "Everything in it is deleted for good. This cannot be undone.", "Empty Trash", "trash"],
        _ => return None,
    })
}
/// The question of a menu, then what it is about. The menu closes at once; what fails is said in the menu bar.
#[tauri::command]
pub async fn menu_ask(app: AppHandle, window: WebviewWindow, what: String) -> Result<(), String> {
    if window.label() != "panel" { return Err("Only the menus can do that.".into()); }
    ask_for(&app, &what)
}
/// Comes back at once. Nothing happens without a yes to the question.
pub fn ask_for(app: &AppHandle, what: &str) -> Result<(), String> {
    let [title, text, yes, icon] = question(what).ok_or("There is no such command.")?;
    if app.state::<AppState>().safe && what != "quit" { return Err(SAFE.into()); }
    let (app, what) = (app.clone(), what.to_string());
    crate::background::aside(move || {
        let done = ask(&app, title, text, yes, icon).and_then(|yes| match what.as_str() {
            _ if !yes => Ok(()),
            "quit" => { state::shutdown(&app); app.exit(0); Ok(()) }
            "empty-trash" => empty_trash(),
            power => vt_system::power::action(power),
        });
        if let Err(e) = done { let _ = app.emit("menu-failed", state::plain(e, "That did not work.")); }
    });
    Ok(())
}
/// Only after `ask`: Windows does not ask once more.
fn empty_trash() -> Result<(), String> {
    use windows::Win32::UI::Shell::{SHEmptyRecycleBinW, SHERB_NOCONFIRMATION};
    if cfg!(test) { return Err("Not in a test.".into()); }
    unsafe { SHEmptyRecycleBinW(None, windows::core::PCWSTR::null(), SHERB_NOCONFIRMATION) }.map_err(|e| { state::log(&e.to_string()); "The Trash could not be emptied.".into() })
}

// ---------- About This PC ----------
#[derive(Debug, Serialize)]
pub struct Facts { name: String, maker: String, laptop: bool, chip: String, memory: String, disk: String, windows: String, version: String, mac_into_pc: &'static str }

fn registry(key: &str, value: &str) -> String {
    use windows::{core::HSTRING, Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ}};
    let mut b = [0u16; 260];
    let mut n = size_of_val(&b) as u32;
    let read = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(key), &HSTRING::from(value), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr().cast()), Some(&mut n)) };
    if read.is_err() { return String::new(); }
    String::from_utf16_lossy(&b).trim_matches(['\0', ' ']).split('\0').next().unwrap_or("").to_string()
}
/// "13th Gen Intel(R) Core(TM) i7-1360P CPU @ 2.20GHz" is "Intel Core i7-1360P".
fn chip_name(raw: &str) -> String {
    let raw = raw.replace("(R)", " ").replace("(TM)", " ").replace("(tm)", " ");
    let raw = raw.split(" @").next().unwrap_or("").split(" with ").next().unwrap_or("");
    let words: Vec<&str> = raw.split_whitespace().filter(|w| !matches!(*w, "CPU" | "Processor" | "Gen") && !w.ends_with("-Core")).collect();
    let from = usize::from(words.first().is_some_and(|w| w.ends_with("th") && w.starts_with(|c: char| c.is_ascii_digit())));
    words[from.min(words.len())..].join(" ")
}
/// What people call this PC. Many makers leave the text of the board maker in there.
fn pc_name(family: &str, product: &str) -> String {
    let real = |n: &&str| !n.is_empty() && !["to be filled", "system product", "default string", "o.e.m", "not applicable", "none", "all series"].iter().any(|b| n.to_lowercase().contains(b));
    let spoken = |n: &&str| n.contains(' ') && !n.contains('_');
    [family, product].into_iter().filter(real).find(spoken).or([product, family].into_iter().find(real)).unwrap_or("This PC").to_string()
}
/// Windows 11 still calls itself Windows 10 there.
fn windows_name(product: &str, build: u32) -> String { if build >= 22000 { product.replacen("Windows 10", "Windows 11", 1) } else { product.to_string() } }

#[tauri::command]
pub async fn pc_facts() -> Result<Facts, String> { run(|| Ok(facts())).await }
fn facts() -> Facts {
    use windows::{core::HSTRING, Win32::{Storage::FileSystem::GetVolumeInformationW, System::{Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS}, SystemInformation::{GetPhysicallyInstalledSystemMemory, GlobalMemoryStatusEx, MEMORYSTATUSEX}}}};
    const BIOS: &str = "HARDWARE\\DESCRIPTION\\System\\BIOS";
    const NT: &str = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let (mut label, mut kb, mut power) = ([0u16; 261], 0u64, SYSTEM_POWER_STATUS::default());
    unsafe {
        let _ = GetVolumeInformationW(&HSTRING::from(format!("{drive}\\")), Some(&mut label), None, None, None, None);
        if GetPhysicallyInstalledSystemMemory(&mut kb).is_err() {
            let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
            if GlobalMemoryStatusEx(&mut m).is_ok() { kb = m.ullTotalPhys / 1024; }
        }
        let _ = GetSystemPowerStatus(&mut power);
    }
    let label = String::from_utf16_lossy(&label);
    let label = label.split('\0').next().filter(|l| !l.trim().is_empty()).unwrap_or("Local Disk");
    let build = registry(NT, "CurrentBuildNumber");
    let release = registry(NT, "DisplayVersion");
    Facts {
        name: pc_name(&registry(BIOS, "SystemFamily"), &registry(BIOS, "SystemProductName")),
        maker: registry(BIOS, "SystemManufacturer"),
        laptop: power.BatteryFlag & 128 == 0 && power.BatteryFlag != 255,
        chip: chip_name(&registry("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0", "ProcessorNameString")),
        memory: format!("{} GB", (kb as f64 / 1024.0 / 1024.0).round()),
        disk: format!("{label} ({drive})"),
        windows: windows_name(&registry(NT, "ProductName"), build.parse().unwrap_or(0)),
        version: if release.is_empty() { build } else { format!("{release} ({build})") },
        mac_into_pc: env!("CARGO_PKG_VERSION"),
    }
}

// ---------- Force Quit ----------
/// One app with all its windows. id: its program, lower case; "finder" for the Finder, which starts anew instead of ending.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Running { id: String, name: String, icon: String, hung: bool }
const FINDER: &str = "finder";
const PATIENCE: Duration = Duration::from_secs(5);
/// The longest wait for apps that Windows was told to end.
const GOING: Duration = Duration::from_secs(8);
/// Its windows are gone: so long it may still save and end by itself.
const AFTER: Duration = Duration::from_millis(1500);

/// Parts of Windows itself that people use as apps. Everything else in its folder is needed for the PC to go on.
const TOOLS: [&str; 15] = ["notepad.exe", "mspaint.exe", "calc.exe", "wordpad.exe", "write.exe", "charmap.exe", "snippingtool.exe", "magnify.exe", "cmd.exe", "powershell.exe", "powershell_ise.exe", "mmc.exe",
    "regedit.exe", "taskmgr.exe", "systemsettings.exe"];
/// `exe`: the full path of a program. Never one of Windows, never ourselves, never one that Windows does not name.
fn may_end(exe: &str, ours: &str, windows: &str) -> bool {
    let low = |s: &str| s.replace('/', "\\").to_lowercase();
    let (exe, ours, windows) = (low(exe), low(ours), low(windows));
    let name = exe.rsplit('\\').next().unwrap_or("");
    if !exe.contains(":\\") || !name.ends_with(".exe") || exe == ours || name == "mac_into_pc.exe" || name == "explorer.exe" { return false; }
    !exe.starts_with(&format!("{}\\", windows.trim_end_matches('\\'))) || TOOLS.contains(&name)
}
fn may(exe: &str) -> bool {
    let ours = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    may_end(exe, &ours, &std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()))
}
fn is_finder(w: &WindowInfo) -> bool { is_our_finder(w) || w.exe.to_lowercase().ends_with("\\explorer.exe") }

/// The apps with windows, by name, and the Finder.
fn running(windows: &[WindowInfo], may: impl Fn(&str) -> bool, hung: impl Fn(i64) -> bool) -> Vec<Running> {
    let mut list: Vec<Running> = Vec::new();
    for w in windows {
        let id = if is_finder(w) { FINDER.to_string() } else if may(&w.exe) { w.exe.to_lowercase() } else { continue };
        match list.iter_mut().find(|r| r.id == id) {
            Some(r) => r.hung |= hung(w.hwnd),
            None if id == FINDER => list.push(Running { id, name: "Finder".into(), icon: "explorer.exe".into(), hung: hung(w.hwnd) }),
            None => list.push(Running { id, name: if w.app_name.is_empty() { w.title.clone() } else { w.app_name.clone() }, icon: if w.target.is_empty() { w.exe.clone() } else { w.target.clone() }, hung: hung(w.hwnd) }),
        }
    }
    if !list.iter().any(|r| r.id == FINDER) { list.push(Running { id: FINDER.into(), name: "Finder".into(), icon: "explorer.exe".into(), hung: false }); }
    list.sort_by_key(|r| (r.id == FINDER, r.name.to_lowercase())); // the Finder last, as on the Mac
    list
}
fn is_hung(hwnd: i64) -> bool { unsafe { IsHungAppWindow(HWND(hwnd as _)) }.as_bool() }

#[tauri::command]
pub async fn force_list() -> Result<Vec<Running>, String> { run(|| Ok(running(&vt_win::list_windows(), may, is_hung))).await }

/// True: ended (or started anew). False: the person said no.
#[tauri::command]
pub async fn force_end(app: AppHandle, id: String) -> Result<bool, String> {
    if app.state::<AppState>().safe { return Err(SAFE.into()); }
    run(move || {
        let find = || running(&vt_win::list_windows(), may, is_hung).into_iter().find(|r| r.id == id);
        let Some(r) = find() else { return Err("That app is not running any more.".into()) };
        let finder = id == FINDER;
        let (title, text, yes) = if finder { (String::from("Do you want to relaunch the Finder?"), "Its windows close, and a new one opens.", "Relaunch") }
            else { (format!("Do you want to force \u{201c}{}\u{201d} to quit?", r.name), "You will lose any unsaved changes.", "Force Quit") };
        if !ask(&app, &title, text, yes, &r.icon)? { return Ok(false); }
        // Looked up anew: the question may have stood there for a long time.
        let windows: Vec<WindowInfo> = vt_win::list_windows().into_iter().filter(|w| if finder { is_finder(w) } else { !is_finder(w) && w.exe.to_lowercase() == id && may(&w.exe) }).collect();
        // The processes, not the windows, say whether it is gone: many apps only hide theirs and live on beside the clock.
        // Asked for now, because a closed window has none. The frame of an app from the Store belongs to a program of Windows.
        let mut pids: Vec<u32> = windows.iter().flat_map(|w| pids_of(handle(w))).filter(|p| runs(*p, &id)).collect();
        pids.sort_unstable();
        pids.dedup();
        let patience = if windows.iter().any(|w| is_hung(w.hwnd)) { AFTER } else { PATIENCE }.as_millis() as u64;
        for w in &windows { vt_win::close_window(w.hwnd); }
        let closed = || windows.iter().all(|w| !unsafe { IsWindow(Some(handle(w))) }.as_bool() || !unsafe { IsWindowVisible(handle(w)) }.as_bool());
        let over = || !pids.is_empty() && !pids.iter().any(|p| runs(*p, &id));
        let all_closed = within(patience, || closed() || over());
        if finder { commands::open_target(&app, "explorer.exe", None)?; return Ok(true); }
        if over() || (all_closed && (pids.is_empty() || within(AFTER.as_millis() as u64, over))) { return Ok(true); }
        let ended: Vec<Result<Look, String>> = pids.iter().filter_map(|p| end(*p, &id)).collect();
        let until = Instant::now() + GOING; // for all of them together
        let went = ended.iter().flatten().all(|p| p.went(until));
        if over() { return Ok(true); } // also when the last of them went by itself in this moment
        if ended.is_empty() { return Err("Windows did not let Mac_into_pc end this app.".into()); }
        ended.into_iter().collect::<Result<Vec<_>, String>>()?;
        // Windows takes its time on a busy PC. Never say that an app is gone while it is still there.
        if went { Ok(true) } else { Err("Windows is still closing this app. Look again in a moment.".into()) }
    }).await
}

/// The process of a window and of the windows in it.
fn pids_of(h: HWND) -> Vec<u32> {
    unsafe extern "system" fn each(h: HWND, to: windows::Win32::Foundation::LPARAM) -> windows::core::BOOL {
        let mut one = 0;
        GetWindowThreadProcessId(h, Some(&mut one));
        (*(to.0 as *mut Vec<u32>)).push(one);
        true.into()
    }
    let mut pids = vec![pid(h)];
    let _ = unsafe { EnumChildWindows(Some(h), Some(each), windows::Win32::Foundation::LPARAM(&raw mut pids as isize)) };
    pids
}

/// A process that is only looked at. Its number stays with it for as long as this is kept.
struct Look(HANDLE);
impl Drop for Look { fn drop(&mut self) { let _ = unsafe { CloseHandle(self.0) }; } }
impl Look {
    fn at(pid: u32) -> Option<Look> { if pid == 0 { return None; } unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok().map(Look) }
    /// Its full path. None: Windows does not say, or it has ended.
    fn exe(&self) -> Option<String> {
        let (mut path, mut n) = ([0u16; 1024], 1024);
        unsafe { QueryFullProcessImageNameW(self.0, PROCESS_NAME_WIN32, windows::core::PWSTR(path.as_mut_ptr()), &mut n) }.ok()?;
        Some(String::from_utf16_lossy(&path[..(n as usize).min(path.len())]))
    }
    /// Whether it has ended by then. Only for one that was opened to be waited for.
    fn went(&self, until: Instant) -> bool {
        let left = until.saturating_duration_since(Instant::now()).as_millis() as u32;
        unsafe { WaitForSingleObject(self.0, left) == WAIT_OBJECT_0 }
    }
}

/// This process still runs, and it is this program.
fn runs(pid: u32, id: &str) -> bool {
    let Some(look) = Look::at(pid) else { return false };
    if look.exe().is_none_or(|e| e.to_lowercase() != id) { return false; }
    // One that has ended keeps its number while somebody still holds it.
    !unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }.map(Look).is_ok_and(|p| unsafe { WaitForSingleObject(p.0, 0) } == WAIT_OBJECT_0)
}

/// Tells it to end and does not wait. None: another program than the one that was asked about, or one that Windows needs.
fn end(pid: u32, id: &str) -> Option<Result<Look, String>> {
    if pid == std::process::id() { return None; }
    let look = Look::at(pid)?;
    let mut critical = windows::core::BOOL::from(true);
    let _ = unsafe { IsProcessCritical(look.0, &mut critical) }; // stays true when Windows does not say
    let exe = look.exe()?;
    if critical.as_bool() || exe.to_lowercase() != id || !may(&exe) { return None; }
    let Ok(p) = unsafe { OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid) }.map(Look) else { return Some(Err(ADMIN.into())) };
    if unsafe { TerminateProcess(p.0, 1) }.is_err() { return Some(Err("Windows did not let Mac_into_pc end this app.".into())); }
    Some(Ok(p))
}

/// Ctrl+Alt+Esc opens Force Quit. True: the key is ours. Asked for by the menu bar; not in a safe run and not before Start in the welcome.
#[tauri::command]
pub async fn force_key(app: AppHandle) -> bool {
    static KEY: OnceLock<bool> = OnceLock::new();
    let st = app.state::<AppState>();
    if st.safe || !lock(&st.settings).welcomed { return false; }
    let handle = app.clone();
    run(move || Ok(*KEY.get_or_init(|| {
        let (tell, told) = std::sync::mpsc::channel();
        let begun = std::thread::Builder::new().name("force key".into()).spawn(move || unsafe {
            let ours = RegisterHotKey(None, 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_ESCAPE.0 as u32).is_ok(); // goes with this thread
            let _ = tell.send(ours);
            let mut m = MSG::default();
            while ours && GetMessageW(&mut m, None, 0, 0).as_bool() {
                if m.message != WM_HOTKEY { continue; }
                let app = handle.clone();
                crate::background::aside(move || if let Err(e) = crate::small::open(&app, "force", serde_json::Value::Null) { let _ = app.emit("menu-failed", state::plain(e, "Force Quit could not open.")); });
            }
        });
        begun.is_ok() && told.recv_timeout(Duration::from_secs(2)).unwrap_or(false)
    }))).await.unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    const MENUS: &str = include_str!("../../ui/panel/menus.js");
    const APP: &str = include_str!("../../ui/panel/app.js");
    const MAIN: &str = include_str!("../../ui/panel/menu.js");

    /// The words in the page (`"do:save"`) with the string after each, which is its shortcut.
    fn used(page: &str) -> Vec<(&str, &str)> {
        page.split("\"do:").skip(1).map(|rest| {
            let mut parts = rest.split('"');
            let word = parts.next().unwrap_or("");
            (word, if parts.next() == Some(", ") { parts.next().unwrap_or("") } else { "" })
        }).collect()
    }
    fn shown(keys: &[VIRTUAL_KEY]) -> String {
        keys.iter().map(|k| match *k {
            VK_CONTROL => "Ctrl".into(), VK_SHIFT => "Shift".into(), VK_MENU => "Alt".into(), VK_LWIN => "Win".into(),
            VK_OEM_PLUS => "+".into(), VK_OEM_MINUS => "-".into(), VK_OEM_PERIOD => ".".into(), VK_OEM_COMMA => ",".into(),
            VK_LEFT => "Left".into(), VK_RIGHT => "Right".into(), VK_UP => "Up".into(), VK_DELETE => "Del".into(), VK_RETURN => "Enter".into(),
            VK_F5 => "F5".into(), VK_F11 => "F11".into(),
            k => char::from(k.0 as u8).to_string(),
        }).collect::<Vec<String>>().join("+")
    }

    #[test]
    fn every_word_of_the_menus_is_known_and_shows_its_real_keys() {
        let code: String = MENUS.lines().filter(|l| !l.starts_with("//")).collect();
        let menus = used(&code);
        assert!(menus.len() > 30, "{}", menus.len());
        for (word, hint) in menus {
            match act(word) {
                Some(Act::Keys(keys) | Act::Files(keys)) => assert_eq!(hint, shown(keys), "{word}"),
                Some(_) => {}
                None => panic!("{word} is in menus.js but does nothing"),
            }
        }
        assert!(APP.contains("{ what: `settings:${front.hwnd}` }") && MENUS.contains("what: front ? `${what}:${front.hwnd}` : what") && act("settings").is_some());
        assert!(MAIN.contains("\"next\"") && MAIN.contains("\"previous\""));
    }

    fn words<'a>(page: &'a str, start: &'a str) -> Vec<&'a str> { page.lines().filter(|l| !l.starts_with("//")).flat_map(|l| l.split(start).skip(1)).filter_map(|rest| rest.split('"').next()).collect() }

    #[test]
    fn the_menus_of_our_finder_speak_its_words() {
        let told = words(MENUS, "\"tell:");
        assert!(told.len() > 20, "{}", told.len());
        for word in &told { assert!(matches!(parse(&format!("tell:{word}:5")), Some((Act::Tell(w), Some(5))) if w == *word), "{word}"); }
        for word in TOLD { assert!(told.contains(&word), "{word} is in no menu"); }
        for bad in ["tell:", "tell:save", "tell:rename:x", "tell:go:C:\\", "rename:5"] { assert_eq!(parse(bad), None, "{bad}"); }
        assert_eq!(parse("fill-screen:5"), Some((Act::Full, Some(5))));
    }

    #[test]
    fn every_place_in_the_menu_go_is_known() {
        let places = words(MENUS, "\"go:");
        assert!(places.len() >= 10, "{places:?}");
        for word in &places { assert!(place(word).is_some(), "{word}"); }
        for bad in ["", "shell:Personal", "C:\\", "Trash"] { assert_eq!(place(bad), None); }
    }

    #[test]
    fn a_typed_path_must_be_there() {
        let home = std::env::temp_dir();
        let known = |typed: &str| typed_path(typed, Some(std::env::temp_dir()));
        assert_eq!(known("~"), Some(home.clone()));
        assert_eq!(known(&format!(" \"{}\" ", home.display())), Some(home.clone()));
        assert_eq!(known(&home.to_string_lossy().replace('\\', "/")), Some(home));
        for bad in ["", "Downloads", "..", "~sam", "C:\\no such folder 1", "~\\no such folder 1"] { assert_eq!(known(bad), None, "{bad}"); }
        assert_eq!(typed_path("~", None), None);
        for (typed, says) in [("\\\\attic\\music", "server"), (" \"//attic/music\"", "server"), ("C:\\nowhere", "folder with"), ("~\\nowhere", "folder with"), ("", "folder with")] { assert!(not_there(typed).contains(says), "{typed}"); }
    }

    #[test]
    fn words_become_keys() {
        assert_eq!(act("save-as"), Some(Act::Keys(&[VK_CONTROL, VK_SHIFT, VK_S])));
        assert_eq!(act("emoji"), Some(Act::Keys(&[VK_LWIN, VK_OEM_PERIOD])));
        assert_eq!((act("left-side"), act("bottom-right"), act("previous-size")), (Some(Act::Place(Spot::Left)), Some(Act::Place(Spot::BottomRight)), Some(Act::Previous)));
        for bad in ["", "Save", "ctrl+s", "next", "save "] { assert_eq!(act(bad), None, "{bad}"); }
        assert_eq!((step("next"), step("previous"), step("save")), (Some(1), Some(-1), None));
    }

    #[test]
    fn a_menu_speaks_only_for_the_window_it_was_built_for() {
        assert_eq!(parse("to-bin:12345"), Some((Act::Files(&[VK_DELETE]), Some(12345))));
        assert_eq!(parse("show-desktop"), Some((Act::ShowDesktop, None)));
        for bad in ["to-bin:", "to-bin:x", "to-bin:1:2", ":5", "nothing:5"] { assert_eq!(parse(bad), None, "{bad}"); }
        assert!(same_window(Some(7), 7) && same_window(None, 7) && !same_window(Some(8), 7));
    }

    #[test]
    fn file_commands_go_to_a_file_window_only_and_with_no_key_held() {
        for word in ["to-bin", "new-folder", "get-info", "as-icons", "as-list", "as-columns"] { assert!(matches!(act(word), Some(Act::Files(_))), "{word}"); }
        let m = |exe: &str, class: &str| Moment { in_front: true, exe: exe.into(), class: class.into(), hands_off: true };
        let good = || m("C:\\Windows\\Explorer.EXE", "CabinetWClass");
        assert_eq!(refusal(true, &good()), None);
        for other in [m("C:\\Windows\\explorer.exe", "Progman"), m("C:\\Apps\\Word.exe", "CabinetWClass"), m("", "CabinetWClass"), m("C:\\explorer.exe\\a.exe", "CabinetWClass")] {
            assert!(refusal(true, &other).is_some(), "{} {}", other.exe, other.class);
            assert_eq!(refusal(false, &other), None, "other keys go to every app");
        }
        for files in [true, false] {
            assert_eq!(refusal(files, &Moment { hands_off: false, ..good() }), Some(HANDS));
            assert!(refusal(files, &Moment { in_front: false, ..good() }).is_some());
        }
    }

    #[test]
    fn programs_with_more_rights_are_out_of_reach() {
        assert!(out_of_reach(Some(false), || Some(true)) && out_of_reach(Some(false), || None) && out_of_reach(None, || Some(true)));
        assert!(!out_of_reach(Some(false), || Some(false)) && !out_of_reach(Some(true), || Some(true)) && !out_of_reach(Some(true), || None));
        assert!(elevated(std::process::id()).is_some(), "Windows says it of ourselves");
        assert_eq!(elevated(0), None);
    }

    #[test]
    fn every_key_that_goes_down_comes_up() {
        assert_eq!(strokes(&[VK_CONTROL, VK_SHIFT, VK_N]), [(VK_CONTROL, true), (VK_SHIFT, true), (VK_N, true), (VK_N, false), (VK_SHIFT, false), (VK_CONTROL, false)]);
    }

    const ALL: [Spot; 10] = [Spot::Fill, Spot::Center, Spot::Left, Spot::Right, Spot::Top, Spot::Bottom, Spot::TopLeft, Spot::TopRight, Spot::BottomLeft, Spot::BottomRight];
    const fn r(x: i32, y: i32, w: i32, h: i32) -> Rect { Rect { x, y, w, h } }

    #[test]
    fn the_places_at_three_scales_over_the_dock_and_on_a_second_monitor() {
        // The work area is what the menu bar (34) and the dock (72) leave free. The last one: left of the first and higher, no dock.
        // work, scale, a window; then fill, centre, left, right, top, bottom, and the quarters.
        let table = [
            (r(0, 34, 1920, 974), 1.0, r(5, 40, 800, 600), [r(8, 42, 1904, 958), r(560, 221, 800, 600), r(8, 42, 948, 958), r(964, 42, 948, 958), r(8, 42, 1904, 475), r(8, 525, 1904, 475),
                r(8, 42, 948, 475), r(964, 42, 948, 475), r(8, 525, 948, 475), r(964, 525, 948, 475)]),
            (r(0, 51, 1920, 921), 1.5, r(5, 60, 800, 600), [r(12, 63, 1896, 897), r(560, 211, 800, 600), r(12, 63, 942, 897), r(966, 63, 942, 897), r(12, 63, 1896, 442), r(12, 518, 1896, 442),
                r(12, 63, 942, 442), r(966, 63, 942, 442), r(12, 518, 942, 442), r(966, 518, 942, 442)]),
            (r(0, 68, 3840, 1948), 2.0, r(9, 99, 1600, 1200), [r(16, 84, 3808, 1916), r(1120, 442, 1600, 1200), r(16, 84, 1896, 1916), r(1928, 84, 1896, 1916), r(16, 84, 3808, 950), r(16, 1050, 3808, 950),
                r(16, 84, 1896, 950), r(1928, 84, 1896, 950), r(16, 1050, 1896, 950), r(1928, 1050, 1896, 950)]),
            (r(-2560, -300, 2560, 1440), 1.0, r(-900, -100, 800, 600), [r(-2552, -292, 2544, 1424), r(-1680, 120, 800, 600), r(-2552, -292, 1268, 1424), r(-1276, -292, 1268, 1424), r(-2552, -292, 2544, 708), r(-2552, 424, 2544, 708),
                r(-2552, -292, 1268, 708), r(-1276, -292, 1268, 708), r(-2552, 424, 1268, 708), r(-1276, 424, 1268, 708)]),
        ];
        for (work, k, now, want) in table {
            for (spot, want) in ALL.into_iter().zip(want) { assert_eq!(spot_rect(work, k, spot, now, 0), want, "{spot:?} at {k}"); }
        }
    }

    #[test]
    fn a_dock_that_keeps_no_space_free_is_not_covered() {
        let high = px(windows_ui::shelf(54), 1.5);
        assert_eq!(over_dock(r(0, 51, 1920, 1029), 1080, high), r(0, 51, 1920, 909), "80 at 150 %");
        assert_eq!(over_dock(r(0, 51, 1920, 957), 1008, high), r(0, 51, 1920, 837), "it stands on the Windows taskbar");
        assert_eq!(over_dock(r(0, 51, 1920, 909), 1080, high), r(0, 51, 1920, 909), "never twice");
        assert_eq!(over_dock(r(0, 51, 1920, 1029), 1080, 0), r(0, 51, 1920, 1029));
        assert_eq!(over_dock(r(-1920, -300, 1920, 1080), 780, 0), r(-1920, -300, 1920, 1080));
    }

    #[test]
    fn no_place_leaves_the_work_area_and_a_strip_has_room_above() {
        for (work, k) in [(r(0, 34, 1921, 975), 1.0), (r(-1707, 11, 1707, 1013), 1.25), (r(1920, -777, 1365, 701), 1.75), (r(0, 0, 1023, 555), 2.0)] {
            let g = (8.0 * k) as i32;
            for extra in [0, (28.0 * k) as i32] {
                let at = |spot| spot_rect(work, k, spot, r(0, 0, 300, 200), extra);
                for spot in ALL {
                    let p = at(spot);
                    assert!(p.x >= work.x + g && p.y - extra >= work.y + g && p.x + p.w <= work.x + work.w - g && p.y + p.h <= work.y + work.h - g, "{spot:?} {p:?} in {work:?}");
                }
                let (a, b, c, d) = (at(Spot::TopLeft), at(Spot::TopRight), at(Spot::BottomLeft), at(Spot::BottomRight));
                assert!((g..=g + 1).contains(&(b.x - a.x - a.w)) && (g..=g + 1).contains(&(c.y - extra - a.y - a.h)), "one gap between them");
                assert_eq!((b.x + b.w, d.y + d.h, a.w, a.h), (work.x + work.w - g, work.y + work.h - g, d.w, d.h));
            }
        }
        let large = spot_rect(r(0, 34, 1280, 700), 1.0, Spot::Center, r(0, 0, 1500, 900), 28);
        assert_eq!(large, r(8, 70, 1500, 900), "its title can be reached");
        assert_eq!(top_extra(HWND::default()), 0);
    }

    #[test]
    fn the_invisible_border_lies_outside_the_place() {
        let (outer, seen) = (r(100, 100, 816, 608), r(108, 100, 800, 600));
        assert_eq!(with_border(r(8, 42, 948, 958), outer, seen), r(0, 42, 964, 966));
        assert_eq!(with_border(r(8, 42, 948, 958), outer, outer), r(8, 42, 948, 958), "without one nothing is added");
    }

    #[test]
    fn the_previous_size_lasts_until_the_window_is_moved_by_hand() {
        let (own, left, right, hand) = (r(300, 200, 800, 600), r(0, 42, 964, 966), r(956, 42, 964, 966), r(400, 42, 964, 966));
        let mut past = Past::default();
        assert_eq!(past.of(1, 7, own), None);
        past.placed(1, 7, own, false, left, left);
        past.placed(1, 7, left, false, right, right);
        assert_eq!(past.of(1, 7, right).map(|k| (k.before, k.zoomed)), Some((own, false)), "not the first half");
        assert_eq!((past.of(1, 7, hand), past.of(1, 8, right), past.of(2, 7, right)), (None, None, None), "moved, another program, another window");
        past.placed(1, 7, hand, false, left, left);
        assert_eq!(past.of(1, 7, left).map(|k| k.before), Some(hand));
        // A terminal takes whole lines only, or answers late.
        let short = r(0, 42, 964, 950);
        past.placed(2, 7, own, true, left, short);
        for now in [left, short] { assert_eq!(past.of(2, 7, now).map(|k| (k.before, k.zoomed)), Some((own, true))); }
        // Made large since then: that is what it goes back to.
        past.placed(2, 7, short, true, right, right);
        assert_eq!(past.of(2, 7, right).map(|k| (k.before, k.zoomed)), Some((short, true)));
    }

    #[test]
    fn windows_are_arranged_in_places_that_do_not_overlap() {
        let work = r(0, 34, 1920, 974);
        for (word, n) in [("left-right", 2), ("right-left", 2), ("top-bottom", 2), ("left-quarters", 3), ("quarters", 4)] {
            let Some(Act::Arrange(spots)) = act(word) else { panic!("{word}") };
            assert_eq!(spots.len(), n);
            let at: Vec<Rect> = spots.iter().map(|s| spot_rect(work, 1.0, *s, r(0, 0, 300, 200), 0)).collect();
            for (i, a) in at.iter().enumerate() { for b in &at[i + 1..] {
                assert!(a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y, "{word}: {a:?} {b:?}");
            } }
        }
    }

    #[test]
    fn only_apps_may_be_ended() {
        let may = |exe: &str| may_end(exe, "D:\\Tools\\Mac_into_pc\\mac_into_pc.exe", "C:\\Windows");
        for yes in ["C:\\Program Files\\Writer\\Writer.exe", "C:\\Users\\Sam\\AppData\\Local\\Chat\\chat.exe", "C:/Apps/a.exe", "C:\\Windows\\System32\\notepad.exe", "C:\\Windows\\System32\\Taskmgr.exe",
            "C:\\Program Files\\WindowsApps\\Player_1.0\\Player.exe", "C:\\Windows\\ImmersiveControlPanel\\SystemSettings.exe", "C:\\WindowsTools\\a.exe"] { assert!(may(yes), "{yes}"); }
        for no in ["", "app.exe", "C:\\Apps\\a.dll", "D:\\Tools\\Mac_into_pc\\Mac_into_pc.EXE", "E:\\copy\\mac_into_pc.exe", "C:\\Windows\\explorer.exe", "C:\\Windows\\System32\\csrss.exe", "C:\\Windows\\System32\\winlogon.exe",
            "C:\\Windows\\System32\\services.exe", "C:\\Windows\\System32\\lsass.exe", "C:\\Windows\\System32\\dwm.exe", "C:\\Windows\\System32\\svchost.exe", "C:\\WINDOWS\\system32\\ApplicationFrameHost.exe",
            "C:\\Windows\\SystemApps\\ShellExperienceHost_cw5n1h2txyewy\\ShellExperienceHost.exe", "C:/Windows/System32/sihost.exe"] { assert!(!may(no), "{no}"); }
        assert!(end(std::process::id(), "x").is_none(), "never ourselves");
        assert!(end(0, "").is_none());
    }

    /// A shell of our own without a window: it waits for words that never come.
    #[test]
    fn a_process_is_ended_only_under_its_own_name() {
        use std::{os::windows::process::CommandExt, process::{Command, Stdio}};
        let exe = format!("{}\\System32\\cmd.exe", std::env::var("SystemRoot").unwrap());
        let mut child = Command::new(&exe).args(["/d", "/q", "/k"]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(0x0800_0000).spawn().unwrap();
        let (pid, id) = (child.id(), exe.to_lowercase());
        let other = "c:\\apps\\other.exe";
        let before = (within(3000, || runs(pid, &id)), runs(pid, other), end(pid, other).is_none(), runs(pid, &id));
        // How fast Windows is does not matter here: a scanner can hold an ending process for a long time.
        let ended = end(pid, &id).map(|r| r.map(|p| p.went(Instant::now() + Duration::from_secs(60))));
        let after = runs(pid, &id);
        let _ = child.kill(); // when something above did not do its work
        let _ = child.wait();
        assert_eq!((before, ended, after), ((true, false, true, true), Some(Ok(true)), false));
    }

    #[test]
    fn the_list_has_each_app_once_and_always_the_finder() {
        let w = |hwnd: i64, app: &str, exe: &str, aumid: &str| WindowInfo { hwnd, title: format!("{app} {hwnd}"), exe: exe.into(), aumid: aumid.into(), app_name: app.into(), target: exe.into(), minimized: false, maximized: false, focused: false };
        let all = [w(1, "Writer", "C:\\Apps\\Writer.exe", ""), w(2, "Writer", "C:\\apps\\writer.exe", ""), w(3, "Finder", "C:\\Apps\\mac_into_pc.exe", FINDER_ID), w(4, "File Explorer", "C:\\Windows\\explorer.exe", ""),
            w(5, "System Settings", "C:\\Apps\\mac_into_pc.exe", "MacIntoPc.Settings"), w(6, "chat", "C:\\Apps\\chat.exe", ""), w(7, "Unknown", "", "")];
        let list = running(&all, |e| may_end(e, "C:\\Apps\\mac_into_pc.exe", "C:\\Windows"), |h| h == 2);
        assert_eq!(list.iter().map(|r| (r.name.as_str(), r.hung)).collect::<Vec<_>>(), [("chat", false), ("Writer", true), ("Finder", false)]);
        assert_eq!(running(&[], |_| true, |_| false).len(), 1);
    }

    #[test]
    fn an_answer_counts_once_after_a_calm_moment_and_for_its_own_question() {
        let t = Instant::now();
        let q = Question { id: 5, title: String::new(), text: String::new(), yes: String::new(), icon: String::new(), glass: None, x: 0.0, y: 0.0 };
        let mut asked = Some(Asked { question: q, since: t, answer: None });
        assert!(!answered(&mut None, 5, true, t + CALM));
        assert!(!answered(&mut asked, 5, true, t + CALM / 2) && !answered(&mut asked, 4, true, t + CALM));
        assert!(answered(&mut asked, 5, false, t + CALM));
        assert!(!answered(&mut asked, 5, true, t + 2 * CALM));
        assert_eq!(asked.and_then(|a| a.answer), Some(false));
        for what in ["restart", "shutdown", "signout", "quit", "empty-trash"] {
            assert!(MAIN.contains(&format!("\"{what}\"")) || APP.contains(&format!("\"{what}\"")), "{what} is asked nowhere");
            assert!(question(what).is_some_and(|q| q[0].ends_with('?') && q[1].ends_with('.') && q[1].len() < 90), "{what}");
        }
        for bad in ["", "lock", "sleep", "format"] { assert!(question(bad).is_none(), "{bad}"); }
    }

    #[test]
    fn a_question_stands_in_the_middle_a_fifth_down() {
        assert_eq!(alert_place(r(0, 0, 1920, 1080), 1.0, 233.0), r(830, 205, 260, 233));
        assert_eq!(alert_place(r(0, 0, 3840, 2160), 2.0, 200.0), r(1660, 410, 520, 400));
        let small = alert_place(r(-800, 0, 800, 400), 1.0, 9999.0);
        assert!(small.y == 0 && small.h == 420, "{small:?}");
    }

    #[test]
    fn a_pc_is_called_what_people_call_it() {
        for (raw, name) in [("13th Gen Intel(R) Core(TM) i7-1360P", "Intel Core i7-1360P"), ("Intel(R) Core(TM) i5-8250U CPU @ 1.60GHz", "Intel Core i5-8250U"), ("AMD Ryzen 7 5800H with Radeon Graphics         ", "AMD Ryzen 7 5800H"),
            ("AMD Ryzen 9 7950X 16-Core Processor", "AMD Ryzen 9 7950X"), ("Snapdragon(R) X Elite", "Snapdragon X Elite"), ("", "")] { assert_eq!(chip_name(raw), name); }
        assert_eq!(pc_name("Surface Laptop 5", "Laptop5"), "Surface Laptop 5");
        assert_eq!(pc_name("To be filled by O.E.M.", "System Product Name"), "This PC");
        assert_eq!(pc_name("103C_5335 HP Pavilion", "HP Pavilion 15"), "HP Pavilion 15");
        assert_eq!(pc_name("", "XPS13"), "XPS13");
        assert_eq!((windows_name("Windows 10 Home", 26100), windows_name("Windows 10 Home", 19045)), ("Windows 11 Home".into(), "Windows 10 Home".into()));
        let f = facts();
        assert!(f.memory.ends_with(" GB") && f.memory != "0 GB" && !f.chip.is_empty() && f.disk.ends_with(":)") && f.windows.starts_with("Windows"), "one of the facts is missing");
    }
}
