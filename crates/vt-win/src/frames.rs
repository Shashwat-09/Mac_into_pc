//! The Mac look for the windows of other programs: corners, edge, title bar colour. Only through DWM attributes, nothing is injected.
//! Every window that was changed carries a small mark (a window property), so any process can find it and put it back.
use crate::lights::{self, dwm, rect_of, sized, style, PixelsOf};
use crate::{pump, sys, windows_list, Rect};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_NCRENDERING_ENABLED, DWMWA_TEXT_COLOR,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DEFAULT, DWMWCP_ROUND, DWMWINDOWATTRIBUTE,
};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::{GetCurrentProcessId, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HCF_HIGHCONTRASTON, HIGHCONTRASTW, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::WindowsAndMessaging::*;

// ---------------------------------------------------------------- the rules, without Windows

/// The shell itself: no title bar, or not a window for the user.
const SHELL: [&str; 12] = [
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
    "NotifyIconOverflowWindow",
    "TaskSwitcherWnd",
];
/// Game engines. Without a caption they draw the whole window.
const GAMES: [&str; 6] = ["UnityWndClass", "UnrealWindow", "SDL_app", "GLFW30", "Valve001", "CryENGINE"];
/// Another computer inside a window: what is in it is not ours to dress, and it often fills the screen.
const REMOTE: [&str; 3] = ["TscShellContainerClass", "RAIL_WINDOW", "VMConnectWindow"];
const REMOTE_EXES: [&str; 8] = [
    "mstsc.exe", "msrdc.exe", "msrdcw.exe", "vmconnect.exe", "anydesk.exe", "teamviewer.exe", "parsecd.exe", "vmware-vmx.exe",
];
/// They have the style of a normal title bar but put their own things into it.
const OWN_BAR: [&str; 3] = ["CabinetWClass", "ApplicationFrameWindow", "CASCADIA_HOSTING_WINDOW_CLASS"];

fn is_framed(style: u32, ex: u32, class: &str) -> bool {
    let caption = style & WS_CAPTION.0 == WS_CAPTION.0;
    let click_through = WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0;
    (caption || style & WS_THICKFRAME.0 != 0)
        && style & WS_CHILD.0 == 0
        && ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) == 0
        && ex & click_through != click_through
        && !SHELL.contains(&class)
        && !REMOTE.contains(&class)
        && (caption || !GAMES.contains(&class))
}

fn is_remote(exe: &str) -> bool {
    let name = exe.rsplit('\\').next().unwrap_or(exe);
    REMOTE_EXES.iter().any(|r| r.eq_ignore_ascii_case(name))
}

/// A maximised window with a title bar sticks out of the screen too, but is no full-screen window.
fn fills(window: Rect, screen: Rect, framed_zoom: bool) -> bool {
    let covers = window.x <= screen.x
        && window.y <= screen.y
        && window.x + window.w >= screen.x + screen.w
        && window.y + window.h >= screen.y + screen.h;
    covers && !framed_zoom
}

/// Height of the title bar of Windows, or None when the program uses that place itself. `client`: where the inside of the
/// window starts, `plain`: where it starts in a normal window without a menu.
fn bar_height(client: i32, plain: i32, has_menu: bool) -> Option<i32> {
    if plain <= 0 || client * 10 < plain * 8 {
        return None;
    }
    Some(client.min(if has_menu { plain } else { plain * 5 / 4 }))
}

/// How a window is dressed. `bar`: it has a normal title bar, and whether it is in front. `titled`: `lights` shows the
/// title now, so the text of Windows gets the colour of its ground.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Dress { dark: bool, bar: Option<bool>, titled: bool }

const DEFAULT: u32 = 0xffff_ffff; // DWMWA_COLOR_DEFAULT
const NONE: u32 = 0xffff_fffe; // DWMWA_COLOR_NONE
const NAKED: [(DWMWINDOWATTRIBUTE, u32); 4] = [
    (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DEFAULT.0 as u32),
    (DWMWA_BORDER_COLOR, DEFAULT),
    (DWMWA_CAPTION_COLOR, DEFAULT),
    (DWMWA_TEXT_COLOR, DEFAULT),
];

/// Windows wants blue, green, red.
const fn colour(rgb: u32) -> u32 {
    (rgb & 0xff) << 16 | rgb & 0xff00 | rgb >> 16
}

/// The ground of a window on macOS 27, for the title bars and for the pieces that `lights` lays over them.
pub(crate) const fn bar_colour(dark: bool) -> u32 {
    if dark { 0x1e1e1e } else { 0xffffff }
}

/// The title on it: `--title` of our pages in front. Behind it is grey, but as strong as it has to be to be read.
pub(crate) const fn text_colour(dark: bool, front: bool) -> u32 {
    match (dark, front) {
        (true, true) => 0xdcdcde,
        (true, false) => 0x88888c,
        (false, true) => 0x4a4a4c,
        (false, false) => 0x757579,
    }
}

impl Dress {
    /// The last two are only for a normal title bar. A program with a bar of its own has set those colours itself, and Windows
    /// never tells which: Explorer's row of tabs turned bright blue when it got the default instead.
    fn attributes(&self) -> [(DWMWINDOWATTRIBUTE, u32); 4] {
        let edge = if self.dark { 0x4a4a52 } else { 0xbebec4 };
        let (bar, text) = match (self.bar, self.dark) {
            (None, _) => (DEFAULT, DEFAULT),
            (Some(front), dark) => (colour(bar_colour(dark)), colour(text_colour(dark, front))),
        };
        let text = if self.titled { bar } else { text };
        [
            (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0 as u32),
            (DWMWA_BORDER_COLOR, colour(edge)),
            (DWMWA_CAPTION_COLOR, bar),
            (DWMWA_TEXT_COLOR, text),
        ]
    }
}

// ---------------------------------------------------------------- questions to Windows

fn ex_style(h: HWND) -> u32 {
    unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 }
}

/// None when Windows does not let us look, which is an answer too.
fn is_elevated(pid: u32) -> Option<bool> {
    unsafe {
        let process = sys::Handle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        let mut token = HANDLE::default();
        OpenProcessToken(process.0, TOKEN_QUERY, &mut token).ok()?;
        let token = sys::Handle(token);
        let (mut e, mut n) = (TOKEN_ELEVATION::default(), 0);
        let size = size_of::<TOKEN_ELEVATION>() as u32;
        GetTokenInformation(token.0, TokenElevation, Some((&raw mut e).cast()), size, &mut n).ok()?;
        Some(e.TokenIsElevated != 0)
    }
}

/// It runs as administrator and we do not: it would refuse most of what we ask.
pub(crate) fn above_us(pid: u32) -> bool {
    is_elevated(pid).unwrap_or(true) && !is_elevated(unsafe { GetCurrentProcessId() }).unwrap_or(false)
}

/// Covers its whole screen: a film, a game, a browser after F11. Call with physical pixels.
pub(crate) fn fills_screen(h: HWND) -> bool {
    let Some((window, (screen, _))) = rect_of(h).zip(sys::monitor_rects(sys::monitor_of(h))) else { return false };
    let framed_zoom = unsafe { IsZoomed(h) }.as_bool() && style(h) & WS_CAPTION.0 == WS_CAPTION.0;
    fills(window, sized(screen), framed_zoom)
}

/// A window of another program with a frame of its own, for `frames` and for `lights`. Visible or not.
pub(crate) fn is_dressable(h: HWND) -> bool {
    let (pid, _) = sys::window_ids(h);
    pid != 0
        && !sys::is_ours(pid)
        && is_framed(style(h), ex_style(h), &sys::class_name(h))
        && !above_us(pid)
        && !is_remote(&windows_list::exe_of(pid))
}

/// Height of a normal title bar in the pixels of the window itself. None: the program draws its own, or there is none.
pub(crate) fn title_bar(h: HWND) -> Option<i32> {
    let style = style(h);
    if style & WS_CAPTION.0 != WS_CAPTION.0 || OWN_BAR.contains(&sys::class_name(h).as_str()) {
        return None;
    }
    if dwm::<BOOL>(h, DWMWA_NCRENDERING_ENABLED).is_some_and(|on| !on.as_bool()) {
        return None; // the program paints the frame itself
    }
    let _px = PixelsOf::enter(h);
    let (mut inside, mut plain) = (POINT::default(), RECT::default());
    unsafe {
        ClientToScreen(h, &mut inside).ok().ok()?;
        let dpi = GetDpiForWindow(h);
        AdjustWindowRectExForDpi(&mut plain, WINDOW_STYLE(style), false, WINDOW_EX_STYLE(ex_style(h)), dpi).ok()?;
        bar_height(inside.y - rect_of(h)?.y, -plain.top, !GetMenu(h).is_invalid())
    }
}

fn system_dark() -> bool {
    let (mut light, mut size) = (1u32, size_of::<u32>() as u32);
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let value = Some((&raw mut light).cast());
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, w!("AppsUseLightTheme"), RRF_RT_REG_DWORD, None, value, Some(&mut size)) };
    read.is_ok() && light == 0
}

/// Whether the title bar of this window is dark. Programs without a dark look keep a light one in dark mode too.
pub(crate) fn is_dark(h: HWND, normal: bool) -> bool {
    match dwm::<BOOL>(h, DWMWA_USE_IMMERSIVE_DARK_MODE) {
        Some(dark) if normal || dark.as_bool() => dark.as_bool(),
        _ => system_dark(),
    }
}

pub(crate) fn high_contrast() -> bool {
    let mut c = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    let read = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, c.cbSize, Some((&raw mut c).cast()), Default::default()) };
    read.is_ok() && c.dwFlags.contains(HCF_HIGHCONTRASTON)
}

// ---------------------------------------------------------------- putting on and taking off

const MARK: PCWSTR = w!("MacIntoPcFrame");

/// 0: not dressed. 2: corners, edge and the colours of the title bar; 1 meant the same in older versions. 3: corners and edge only.
fn mark_of(h: HWND) -> usize {
    unsafe { GetPropW(h, MARK) }.0 as usize
}
fn marked(h: HWND) -> bool {
    mark_of(h) != 0
}

/// Which of these Windows took.
fn set(h: HWND, attributes: &[(DWMWINDOWATTRIBUTE, u32)]) -> Vec<bool> {
    #[cfg(test)]
    for (_, v) in attributes.iter().filter(|a| a.0 == DWMWA_CAPTION_COLOR) { open(&tests::CAPTIONS).insert(sys::raw(h), *v); }
    attributes.iter().map(|(what, v)| unsafe { DwmSetWindowAttribute(h, *what, (&raw const *v).cast(), 4) }.is_ok()).collect()
}
/// Whether the colours of the title bar were written under this mark.
fn coloured(mark: usize) -> bool {
    matches!(mark, 1 | 2)
}
/// Takes the colours of the title bar back. `own`: the program draws its bar itself, and there the default would be the
/// accent colour of Windows; "none" gives it its own look again.
fn uncolour(h: HWND, own: bool) {
    set(h, &[(DWMWA_CAPTION_COLOR, if own { NONE } else { DEFAULT }), (DWMWA_TEXT_COLOR, DEFAULT)]);
}
fn is_own_bar(h: HWND) -> bool {
    OWN_BAR.contains(&sys::class_name(h).as_str()) || !unsafe { IsIconic(h) }.as_bool() && title_bar(h).is_none()
}

fn undress(h: HWND) {
    if marked(h) {
        set(h, &NAKED[..2]);
        if coloured(mark_of(h)) { uncolour(h, is_own_bar(h)); }
        let _ = unsafe { RemovePropW(h, MARK) };
    }
    note_bar(sys::raw(h), None);
}

/// Normal title bars in our colour, and whether it is the dark one. Written here, read by `lights`.
static BARS: Mutex<BTreeMap<i64, bool>> = Mutex::new(BTreeMap::new());
/// Windows whose title `lights` shows at this moment. Written by `lights`, read here.
static TITLED: Mutex<BTreeSet<i64>> = Mutex::new(BTreeSet::new());
/// The window that is told when TITLED changes; 0: nobody is dressed.
static HUB: AtomicI64 = AtomicI64::new(0);
const TITLE: u32 = WM_APP + 1;

fn open<T>(m: &'static Mutex<T>) -> MutexGuard<'static, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn note_bar(raw: i64, dark: Option<bool>) {
    let before = match dark {
        Some(dark) => open(&BARS).insert(raw, dark),
        None => open(&BARS).remove(&raw),
    };
    if before != dark {
        lights::bar_changed(raw);
    }
}

/// Some(dark) while this window has a normal title bar in our colour.
pub(crate) fn bar_of(raw: i64) -> Option<bool> {
    open(&BARS).get(&raw).copied()
}

/// `lights` shows the title of this window from now on, or no longer: only that long may the text of Windows be hidden.
pub(crate) fn title_shown(raw: i64, on: bool) {
    let changed = if on { open(&TITLED).insert(raw) } else { open(&TITLED).remove(&raw) };
    let hub = HUB.load(Ordering::SeqCst);
    if changed && hub != 0 {
        let _ = unsafe { PostMessageW(Some(sys::hwnd(hub)), TITLE, WPARAM(raw as usize), LPARAM(0)) };
    }
}

/// Puts back what a run that ended badly left behind. Cheap, may be called any time.
pub fn restore_all() {
    windows_list::top_level().into_iter().for_each(undress);
}

const CLASS: PCWSTR = w!("MacIntoPcFrames");
const AGAIN: usize = 1;
/// A window that has just opened may still be building its title bar, and programs follow a new theme a little later.
const SETTLED: u32 = 300;

struct Hook(HWINEVENTHOOK);
impl Drop for Hook {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWinEvent(self.0) };
    }
}
fn hook(event: u32, (pid, tid): (u32, u32)) -> Result<Hook, String> {
    let hook = unsafe { SetWinEventHook(event, event, None, Some(on_win_event), pid, tid, WINEVENT_OUTOFCONTEXT) };
    if hook.is_invalid() { Err("Windows did not let Mac_into_pc follow the windows.".into()) } else { Ok(Hook(hook)) }
}

struct Wardrobe {
    hub: HWND,
    /// Only these, which may be ours (the example and the tests).
    only: Option<Vec<i64>>,
    hooks: Vec<Hook>,
    /// Tells when the window in front becomes full screen. On its thread only: the pointer would wake us all the time.
    near: Option<Hook>,
    front: Option<HWND>,
    worn: HashMap<i64, Dress>,
    /// To be looked at once more when the timer comes; None: all.
    again: Option<Vec<HWND>>,
    refused: Arc<AtomicU32>,
    _px: sys::PhysicalPixels,
}

impl Wardrobe {
    fn new(only: Option<Vec<i64>>, refused: Arc<AtomicU32>) -> Result<Wardrobe, String> {
        let px = sys::PhysicalPixels::enter();
        let no = |_| "Windows did not let Mac_into_pc follow the windows.".to_string();
        let instance: HINSTANCE = unsafe { GetModuleHandleW(None) }.map_err(no)?.into();
        let class = WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: instance, lpszClassName: CLASS, ..Default::default() };
        // Never shown. Not a message-only window: those are not told about a new theme.
        let hub = unsafe {
            RegisterClassW(&class); // stays: taken away, it would be missing for one that is just starting
            CreateWindowExW(WS_EX_TOOLWINDOW, CLASS, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None)
        }
        .map_err(no)?;
        let mut w = Wardrobe {
            hub, only, hooks: Vec::new(), near: None, front: None, worn: HashMap::new(), again: Some(Vec::new()), refused, _px: px,
        };
        let whose = if w.only.is_some() { (unsafe { GetCurrentProcessId() }, 0) } else { (0, 0) };
        for event in [EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EVENT_OBJECT_SHOW, EVENT_OBJECT_UNCLOAKED] {
            w.hooks.push(hook(event, whose)?);
        }
        HUB.store(sys::raw(hub), Ordering::SeqCst);
        w.turn_front();
        Ok(w)
    }

    fn all(&self) -> Vec<HWND> {
        match &self.only {
            Some(only) => only.iter().map(|&h| sys::hwnd(h)).filter(|&h| sys::is_window(h)).collect(),
            None => windows_list::top_level(),
        }
    }

    fn wanted(&self, h: HWND) -> bool {
        if let Some(only) = &self.only {
            return only.contains(&sys::raw(h)) && !high_contrast();
        }
        unsafe { IsWindowVisible(h) }.as_bool() && is_dressable(h) && !fills_screen(h) && !high_contrast()
    }

    fn dress(&mut self, h: HWND) {
        let raw = sys::raw(h);
        if !self.wanted(h) {
            // A hidden window keeps its dress: it comes back in it.
            if self.worn.contains_key(&raw) && unsafe { IsWindowVisible(h) }.as_bool() {
                undress(h);
                self.worn.remove(&raw);
            }
            return;
        }
        let worn = self.worn.get(&raw).copied().filter(|_| marked(h)); // without the mark it is a new window with an old number
        let normal = if unsafe { IsIconic(h) }.as_bool() {
            worn.is_some_and(|d| d.bar.is_some()) // a minimised window has no inside to measure
        } else {
            title_bar(h).is_some()
        };
        let titled = normal && open(&TITLED).contains(&raw);
        let new = Dress { dark: is_dark(h, normal), bar: normal.then_some(self.front == Some(h)), titled };
        if worn == Some(new) {
            return;
        }
        // No mark, no dress: nobody could find it again after a crash.
        let before = mark_of(h);
        let turned = !normal && coloured(before) && is_own_bar(h); // it had a normal bar and draws its own now
        let mark = if normal || coloured(before) && !turned { 2 } else { 3 };
        if unsafe { SetPropW(h, MARK, Some(HANDLE(std::ptr::without_provenance_mut(mark)))) }.is_err() {
            self.refused.fetch_add(1, Ordering::Relaxed);
            return;
        }
        if turned { uncolour(h, true); }
        let taken = set(h, &new.attributes()[..if normal { 4 } else { 2 }]);
        self.refused.fetch_add(taken.iter().filter(|t| !**t).count() as u32, Ordering::Relaxed);
        note_bar(raw, (normal && taken[2..].iter().all(|t| *t)).then_some(new.dark));
        if self.worn.len() >= 300 {
            self.worn.retain(|&h, _| sys::is_window(sys::hwnd(h)));
        }
        self.worn.insert(raw, new);
    }

    /// The text of the title bar is strong in front and grey behind.
    fn turn_front(&mut self) {
        let h = unsafe { GetForegroundWindow() };
        let before = std::mem::replace(&mut self.front, (!h.is_invalid()).then_some(h));
        if before == self.front {
            return;
        }
        let ids = sys::window_ids(h);
        self.near = (ids.0 != 0 && !sys::is_ours(ids.0)).then(|| hook(EVENT_OBJECT_LOCATIONCHANGE, ids).ok()).flatten();
        for h in [before, self.front].into_iter().flatten() {
            self.dress(h);
        }
    }

    fn on_event(&mut self, event: u32, h: HWND) {
        match event {
            EVENT_SYSTEM_FOREGROUND => {
                self.turn_front();
                self.once_more(h);
            }
            EVENT_OBJECT_LOCATIONCHANGE => {
                if self.front == Some(h) && self.worn.contains_key(&sys::raw(h)) == fills_screen(h) {
                    self.dress(h);
                }
            }
            // Most of these are buttons, menus and tooltips.
            _ if unsafe { GetAncestor(h, GA_ROOT) } == h => {
                self.dress(h);
                self.once_more(h);
            }
            _ => {}
        }
    }

    fn once_more(&mut self, h: HWND) {
        if !self.worn.contains_key(&sys::raw(h)) {
            return;
        }
        if let Some(again) = self.again.as_mut().filter(|a| !a.contains(&h)) {
            again.push(h);
            unsafe { SetTimer(Some(self.hub), AGAIN, SETTLED, None) };
        }
    }

    fn on(&mut self, msg: u32, wp: WPARAM) {
        if msg == TITLE {
            let h = sys::hwnd(wp.0 as i64);
            if self.worn.contains_key(&sys::raw(h)) {
                self.dress(h);
            }
        } else if msg == WM_TIMER {
            let _ = unsafe { KillTimer(Some(self.hub), AGAIN) };
            let list = self.again.replace(Vec::new()).unwrap_or_else(|| self.all());
            list.into_iter().for_each(|h| self.dress(h));
        } else {
            // A new theme, contrast, or a new start of the part of Windows that draws the frames.
            if msg == WM_DWMCOMPOSITIONCHANGED {
                self.worn.clear();
            }
            self.again = None;
            unsafe { SetTimer(Some(self.hub), AGAIN, SETTLED, None) };
        }
    }
}

impl Drop for Wardrobe {
    fn drop(&mut self) {
        let _ = HUB.compare_exchange(sys::raw(self.hub), 0, Ordering::SeqCst, Ordering::SeqCst);
        self.near = None;
        self.hooks.clear();
        self.all().into_iter().for_each(undress);
        let _ = unsafe { DestroyWindow(self.hub) };
    }
}

thread_local! {
    static WARDROBE: RefCell<Option<Wardrobe>> = const { RefCell::new(None) };
}

/// A panic must not leave a callback: it would end the whole program.
fn with_wardrobe(run: impl FnOnce(&mut Wardrobe)) {
    let _ = WARDROBE.try_with(|w| {
        if let Ok(mut w) = w.try_borrow_mut() {
            if let Some(w) = w.as_mut() {
                let _ = catch_unwind(AssertUnwindSafe(|| run(w)));
            }
        }
    });
}

unsafe extern "system" fn on_win_event(_: HWINEVENTHOOK, event: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object == OBJID_WINDOW.0 && child == CHILDID_SELF as i32 && !h.is_invalid() {
        with_wardrobe(|w| w.on_event(event, h));
    }
}

unsafe extern "system" fn on_message(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        TITLE | WM_TIMER | WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DWMCOMPOSITIONCHANGED => {
            with_wardrobe(|w| w.on(msg, wp));
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

struct Guard;
impl Drop for Guard {
    fn drop(&mut self) {
        // Taken out first: destroying the window calls on_message.
        let wardrobe = WARDROBE.try_with(|w| w.try_borrow_mut().ok().and_then(|mut w| w.take())).ok().flatten();
        drop(wardrobe);
    }
}

/// While it lives, every app window has the Mac look. Dropping it puts everything back.
pub struct Frames { stop: pump::Stop, refused: Arc<AtomicU32> }
impl Frames {
    /// How many wishes Windows or a program refused so far.
    pub fn refused(&self) -> u32 {
        self.refused.load(Ordering::Relaxed)
    }
}
impl Drop for Frames {
    fn drop(&mut self) {
        (self.stop)()
    }
}

pub fn start() -> Result<Frames, String> {
    begin(None)
}

/// Only these windows, which may be ours. For trials.
pub fn start_on(windows: &[i64]) -> Result<Frames, String> {
    begin(Some(windows.to_vec()))
}

fn begin(only: Option<Vec<i64>>) -> Result<Frames, String> {
    let refused = Arc::new(AtomicU32::new(0));
    let count = refused.clone();
    let stop = pump::spawn("mac_into_pc frames", move || {
        let mut wardrobe = Wardrobe::new(only, count)?;
        for h in wardrobe.all() {
            wardrobe.dress(h);
        }
        WARDROBE.set(Some(wardrobe));
        Ok(Guard)
    })?;
    Ok(Frames { stop, refused })
}

/// What a window has now, for trials: the mark, and what Windows tells about its attributes (it does not tell all).
pub fn describe(hwnd: i64) -> String {
    let h = sys::hwnd(hwnd);
    let mut out = format!("mark {}", if marked(h) { "yes" } else { "no" });
    out += if bar_of(hwnd).is_some() && open(&TITLED).contains(&hwnd) { ", title by us" } else { ", title by Windows" };
    let names = ["corners", "edge", "bar", "text"];
    for (name, (what, _)) in names.into_iter().zip(NAKED) {
        out += &match dwm::<u32>(h, what) {
            Some(v) => format!(", {name} {v:#x}"),
            None => format!(", {name} not told"),
        };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    const NORMAL: u32 = WS_OVERLAPPEDWINDOW.0;
    /// The colour each title bar got last: Windows does not tell it.
    pub(super) static CAPTIONS: Mutex<BTreeMap<i64, u32>> = Mutex::new(BTreeMap::new());

    #[test]
    fn which_windows_are_dressed() {
        assert!(is_framed(NORMAL, 0, "Notepad"));
        assert!(is_framed(WS_POPUP.0 | WS_CAPTION.0 | WS_SYSMENU.0, 0, "#32770"), "a dialog");
        assert!(is_framed(WS_POPUP.0 | WS_THICKFRAME.0, 0, "Chrome_WidgetWin_1"));
        assert!(!is_framed(WS_POPUP.0, 0, "Splash"), "no frame");
        assert!(!is_framed(WS_POPUP.0 | WS_BORDER.0, 0, "Menu"));
        assert!(!is_framed(NORMAL, WS_EX_TOOLWINDOW.0, "Palette"));
        assert!(!is_framed(NORMAL, WS_EX_NOACTIVATE.0, "Keyboard"));
        assert!(!is_framed(NORMAL, WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0, "Overlay"));
        assert!(!is_framed(NORMAL, 0, "Shell_TrayWnd") && !is_framed(NORMAL, 0, "TscShellContainerClass"));
        assert!(is_framed(NORMAL, 0, "UnityWndClass") && !is_framed(WS_POPUP.0 | WS_THICKFRAME.0, 0, "UnityWndClass"));
        assert!(is_remote("C:\\Windows\\System32\\MSTSC.exe") && !is_remote("C:\\Windows\\notepad.exe") && !is_remote(""));
    }

    #[test]
    fn full_screen_is_not_the_same_as_maximised() {
        let screen = Rect { x: 0, y: 0, w: 1920, h: 1080 };
        assert!(fills(screen, screen, false));
        let zoomed = Rect { x: -8, y: -8, w: 1936, h: 1096 };
        assert!(!fills(zoomed, screen, true) && fills(zoomed, screen, false));
        assert!(!fills(Rect { h: 1040, ..screen }, screen, false));
        let second = Rect { x: 1920, ..screen };
        assert!(!fills(screen, second, false) && fills(second, second, false));
    }

    #[test]
    fn a_normal_title_bar_is_known_by_its_height() {
        // 100, 125, 150 and 200 %
        for plain in [31, 38, 45, 59] {
            assert_eq!(bar_height(plain, plain, false), Some(plain));
            assert_eq!(bar_height(plain + 20, plain, true), Some(plain), "the menu is not part of it");
            assert_eq!(bar_height(0, plain, false), None);
            assert_eq!(bar_height(8, plain, false), None, "a program that keeps only the edge");
        }
        assert_eq!(bar_height(0, 0, false), None);
    }

    #[test]
    fn the_colours_follow_theme_and_front() {
        let get = |dark, bar| Dress { dark, bar, titled: false }.attributes().map(|a| a.1);
        assert_eq!(colour(0x112233), 0x332211);
        assert_eq!(get(false, Some(true)), [2, 0xc4bebe, 0xffffff, 0x4c4a4a]);
        assert_eq!(get(true, Some(true)), [2, 0x524a4a, 0x1e1e1e, 0xdedcdc]);
        for (dark, front) in [(true, true), (true, false), (false, true), (false, false)] {
            let rgb = |c: u32| { let [_, r, g, b] = c.to_be_bytes(); [r, g, b] };
            let c = lights::contrast(rgb(text_colour(dark, front)), rgb(bar_colour(dark)));
            assert!(c >= 4.5, "{dark} {front}: {c}");
        }
        assert_ne!(get(true, Some(true)), get(true, Some(false)));
        assert_eq!(get(true, None)[2..], [DEFAULT, DEFAULT], "own title bars keep their colours");
        assert_eq!(NAKED.map(|a| a.1), [0, DEFAULT, DEFAULT, DEFAULT]);
    }

    #[test]
    fn the_text_of_windows_is_hidden_only_while_ours_is_there() {
        for dark in [true, false] {
            let text = |titled| Dress { dark, bar: Some(true), titled }.attributes();
            assert_eq!(text(true)[3].1, text(true)[2].1);
            assert_ne!(text(false)[3].1, text(false)[2].1);
        }
        let h = hidden();
        let raw = sys::raw(h);
        let mut w = Wardrobe::new(Some(vec![raw]), Default::default()).expect("a wardrobe");
        w.dress(h);
        assert!(bar_of(raw).is_some() && !w.worn[&raw].titled);
        title_shown(raw, true);
        w.on(TITLE, WPARAM(raw as usize));
        assert!(w.worn[&raw].titled);
        title_shown(raw, false);
        w.on(TITLE, WPARAM(raw as usize));
        assert!(!w.worn[&raw].titled);
        drop(w);
        assert!(bar_of(raw).is_none() && !marked(h));
        let _ = unsafe { DestroyWindow(h) };
    }

    /// A window of the test that is never shown.
    pub(crate) fn hidden() -> HWND {
        unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), WS_OVERLAPPEDWINDOW, 50, 50, 600, 400, None, None, None, None) }
            .expect("a hidden window")
    }

    #[test]
    fn puts_on_and_takes_off_a_hidden_window_and_ends_quickly() {
        let h = hidden();
        let raw = sys::raw(h);
        assert!(title_bar(h).is_some_and(|b| b > 20), "{:?}", title_bar(h));
        let frames = start_on(&[raw]).expect("starts");
        println!("on: {}, refused {}, dark {:?}", describe(raw), frames.refused(), dwm::<BOOL>(h, DWMWA_USE_IMMERSIVE_DARK_MODE));
        assert!(marked(h));
        assert_eq!(frames.refused(), 0);
        let begin = Instant::now();
        drop(frames);
        assert!(begin.elapsed() < Duration::from_millis(200), "{:?}", begin.elapsed());
        println!("off: {}", describe(raw));
        assert!(!marked(h));
        let _ = unsafe { DestroyWindow(h) };
    }

    #[test]
    fn the_colours_of_a_bar_that_is_not_ours_are_never_touched() {
        assert_eq!([0, 1, 2, 3].map(coloured), [false, true, true, false]);
        let own = unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), WS_POPUP | WS_THICKFRAME, 50, 50, 600, 400, None, None, None, None) }.expect("a hidden window");
        let normal = hidden();
        let frames = start_on(&[sys::raw(own), sys::raw(normal)]).expect("starts");
        assert_eq!((title_bar(own), mark_of(own), mark_of(normal)), (None, 3, 2));
        let raw = sys::raw(own);
        drop(frames);
        assert!(!marked(own) && !marked(normal));
        assert_eq!(open(&CAPTIONS).get(&raw), None, "nothing was ever written there");
        for h in [own, normal] { let _ = unsafe { DestroyWindow(h) }; }
    }

    #[test]
    fn a_bar_that_becomes_the_programs_own_gets_its_colours_back() {
        let caption = |h| open(&CAPTIONS).get(&sys::raw(h)).copied();
        let h = hidden();
        let raw = sys::raw(h);
        let mut w = Wardrobe::new(Some(vec![raw]), Default::default()).expect("a wardrobe");
        w.dress(h);
        assert_eq!((mark_of(h), caption(h)), (2, Some(w.worn[&raw].attributes()[2].1)));
        let normal = unsafe { SetWindowLongPtrW(h, GWL_STYLE, (WS_POPUP | WS_THICKFRAME).0 as isize) };
        w.dress(h);
        assert_eq!((mark_of(h), caption(h), bar_of(raw)), (3, Some(NONE), None));
        unsafe { SetWindowLongPtrW(h, GWL_STYLE, normal) };
        w.dress(h);
        assert_eq!(mark_of(h), 2, "and a normal one again");
        drop(w);
        assert_eq!((marked(h), caption(h)), (false, Some(DEFAULT)));
        // left by an older version
        for (style, back) in [(normal, DEFAULT), ((WS_POPUP | WS_THICKFRAME).0 as isize, NONE)] {
            unsafe { SetWindowLongPtrW(h, GWL_STYLE, style) };
            set(h, &[(DWMWA_CAPTION_COLOR, 0x112233)]);
            unsafe { SetPropW(h, MARK, Some(HANDLE(std::ptr::without_provenance_mut(1)))) }.expect("a mark");
            undress(h);
            assert_eq!((marked(h), caption(h)), (false, Some(back)));
        }
        let _ = unsafe { DestroyWindow(h) };
    }

    #[test]
    fn a_window_that_dies_in_between_does_no_harm() {
        let h = hidden();
        let frames = start_on(&[sys::raw(h)]).expect("starts");
        let _ = unsafe { DestroyWindow(h) };
        assert!(!is_dressable(h) && title_bar(h).is_none() && !fills_screen(h));
        undress(h);
        drop(frames);
        assert!(start_on(&[0x7fff_fff1]).is_ok());
    }
}
