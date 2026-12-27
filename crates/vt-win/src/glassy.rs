//! Glass behind the windows of Windows itself. Only from outside, by the composition attribute (an accent: blurred, with a
//! tint) and the colour of the title bar. Nothing is injected.
//! Windows tells neither of the two, so what a window had before cannot be read: an accent goes back to none, the title bar
//! to what the kind of the window needs. That kind is in a mark on the window (a window property), for any process to find.
use crate::{folders, frames, pump, sys, windows_list};
use std::cell::RefCell;
use std::collections::HashSet;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicI64, Ordering};
use windows::core::{s, w, BOOL, GUID, PCWSTR};
use windows::Win32::Foundation::{E_NOTIMPL, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CAPTION_COLOR};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Power::{
    GetSystemPowerStatus, RegisterPowerSettingNotification, UnregisterPowerSettingNotification, HPOWERNOTIFY, SYSTEM_POWER_STATUS,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::*;

// ---------------------------------------------------------------- the rules, without Windows

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Way {
    /// Blurred, with a tint.
    Tint,
    /// The same, and the title bar in the grey of the tint: with an accent Windows may paint it in its accent colour.
    TintDark,
}

impl Way {
    pub const ALL: [Way; 2] = [Way::Tint, Way::TintDark];

    pub fn name(self) -> &'static str {
        match self {
            Way::Tint => "tint",
            Way::TintDark => "tint-dark",
        }
    }

    pub fn named(text: &str) -> Option<Way> {
        Way::ALL.into_iter().find(|w| w.name() == text)
    }
}

const COLOUR_DEFAULT: u32 = 0xffff_ffff; // DWMWA_COLOR_DEFAULT
const COLOUR_NONE: u32 = 0xffff_fffe; // DWMWA_COLOR_NONE

const fn grey(dark: bool) -> u32 {
    if dark { 0x202020 } else { 0xf3f3f3 }
}

/// What the title bar gets back. The default is the accent colour of Windows where the user wants it on title bars, and a
/// program that draws its own never showed that: Explorer would stay bright blue. `frames`: its bar here, if it has one.
fn title_back(own_bar: bool, frames: Option<bool>) -> u32 {
    match frames.map(frames::bar_colour) {
        _ if own_bar => COLOUR_NONE,
        Some(c) => (c & 0xff) << 16 | c & 0xff00 | c >> 16, // Windows wants blue, green, red
        None => COLOUR_DEFAULT,
    }
}

/// Which way for which window. Only classes in here are ever touched, and only those looked at on the real screen are in here.
static TABLE: &[(&str, Way)] = &[("CabinetWClass", Way::TintDark)];

const APP_FRAME: &str = "ApplicationFrameWindow";

/// Apps of Windows that live outside its folder.
const PACKAGES: [&str; 5] = [
    "microsoft.windowsnotepad", "microsoft.windowsterminal", "microsoft.windowsterminalpreview", "microsoft.windowscalculator",
    "microsoft.windowsalarms",
];
/// Never, wherever they live: other computers, browsers, films, 3D, a picture of the screen. The last one is only the frame
/// around an app: when nobody knows which app, there is no glass.
const NEVER: [&str; 22] = [
    "mstsc.exe", "msrdc.exe", "msrdcw.exe", "vmconnect.exe", "iexplore.exe", "msedge.exe", "microsoftedge.exe", "msedgewebview2.exe",
    "chrome.exe", "firefox.exe", "opera.exe", "brave.exe", "wmplayer.exe", "video.ui.exe", "microsoft.media.player.exe", "vlc.exe",
    "3dviewer.exe", "dxdiag.exe", "magnify.exe", "windowscamera.exe", "windowssandboxclient.exe", "applicationframehost.exe",
];
/// Parts of a window that show films, 3D or web pages.
const PICTURES: [&str; 8] = [
    "D3D", "OpenGL", "VideoRenderer", "WMPlayer", "CWmpControl", "Chrome_", "MozillaCompositor", "Internet Explorer_Server",
];

fn is_picture(class: &str) -> bool {
    PICTURES.iter().any(|p| class.contains(p))
}

/// `root`: the folder of Windows, small letters, with a backslash at its end.
fn of_windows(exe: &str, root: &str) -> bool {
    let exe = exe.to_lowercase();
    let name = exe.rsplit('\\').next().unwrap_or_default();
    let package = exe.split_once("\\windowsapps\\").and_then(|(_, rest)| rest.split_once('_')).map(|(package, _)| package);
    !NEVER.contains(&name) && (exe.starts_with(root) || package.is_some_and(|p| PACKAGES.contains(&p)))
}

/// What the choice goes by.
#[derive(Debug, Clone, PartialEq)]
struct Seen {
    class: String,
    /// It is a program of Windows itself. False for browsers, players, games and remote desktops. None: a frame whose app
    /// is asleep or still opening.
    of_windows: Option<bool>,
    /// `frames::is_dressable`: a normal window of another program, not run as administrator.
    dressable: bool,
    full_screen: bool,
    /// Films, 3D or web pages in it.
    pictures: bool,
}

fn choose(table: &[(&str, Way)], s: &Seen) -> Option<Way> {
    let way = table.iter().find(|(class, _)| *class == s.class)?.1;
    (s.of_windows == Some(true) && s.dressable && !s.full_screen && !s.pictures).then_some(way)
}

/// Whether Windows itself shows glass now.
fn glass_time(transparency: bool, contrast: bool, saver: bool) -> bool {
    transparency && !contrast && !saver
}

/// What we gave a window, and what it needs back. Fits into the one number a window property holds.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Mark {
    way: Way,
    dark: bool,
    /// It draws its own top rows, as Explorer does.
    own_bar: bool,
}

impl Mark {
    fn pack(&self) -> usize {
        1 | ((self.way == Way::TintDark) as usize) << 1 | (self.dark as usize) << 2 | (self.own_bar as usize) << 3
    }
    fn unpack(n: usize) -> Option<Mark> {
        let way = if n & 2 == 0 { Way::Tint } else { Way::TintDark };
        (n & 1 == 1).then_some(Mark { way, dark: n & 4 != 0, own_bar: n & 8 != 0 })
    }
}

/// ACCENT_POLICY, as Windows has it in no header.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Accent {
    state: u32,
    flags: u32,
    colour: u32,
    animation: u32,
}

// ---------------------------------------------------------------- questions to Windows

const MARK: PCWSTR = w!("MacIntoPcGlass");

fn mark_of(h: HWND) -> Option<Mark> {
    Mark::unpack(unsafe { GetPropW(h, MARK) }.0.addr())
}

fn transparency() -> bool {
    let (mut on, mut size) = (1u32, size_of::<u32>() as u32);
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let value = Some((&raw mut on).cast());
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, w!("EnableTransparency"), RRF_RT_REG_DWORD, None, value, Some(&mut size)) };
    read.is_err() || on != 0
}

fn battery_saver() -> bool {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s) }.is_ok() && s.SystemStatusFlag == 1
}

/// Windows makes glass now: transparency is on, no contrast theme, and the battery is not spared.
pub fn glass_now() -> bool {
    glass_time(transparency(), frames::high_contrast(), battery_saver())
}

unsafe extern "system" fn look_for_pictures(h: HWND, out: LPARAM) -> BOOL {
    let found = is_picture(&sys::class_name(h));
    if found {
        // SAFETY: `out` is the bool that `see` keeps alive for the whole call.
        unsafe { *(out.0 as *mut bool) = true };
    }
    (!found).into()
}

/// Call with physical pixels.
fn see(h: HWND) -> Seen {
    let class = sys::class_name(h);
    // Store apps are in a frame of another program.
    let owner = if class == APP_FRAME {
        unsafe { FindWindowExW(Some(h), None, w!("Windows.UI.Core.CoreWindow"), PCWSTR::null()) }.unwrap_or_default()
    } else {
        h
    };
    let (pid, _) = sys::window_ids(owner);
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()).to_lowercase() + "\\";
    let mut pictures = false;
    let _ = unsafe { EnumChildWindows(Some(h), Some(look_for_pictures), LPARAM(&raw mut pictures as isize)) };
    Seen {
        of_windows: (pid != 0).then(|| of_windows(&windows_list::exe_of(pid), &root)),
        dressable: frames::is_dressable(h),
        full_screen: frames::fills_screen(h),
        pictures,
        class,
    }
}

// ---------------------------------------------------------------- putting on and taking off

/// One call and what Windows said to it.
#[derive(Debug, Clone)]
pub struct Answer {
    pub call: &'static str,
    pub result: windows::core::Result<()>,
}

#[repr(C)]
struct Composition {
    what: u32,
    data: *mut Accent,
    size: usize,
}

/// In no header, so looked up at run time.
fn set_accent(h: HWND, mut accent: Accent) -> windows::core::Result<()> {
    type Call = unsafe extern "system" fn(HWND, *mut Composition) -> BOOL;
    let f = unsafe { GetProcAddress(GetModuleHandleW(w!("user32.dll"))?, s!("SetWindowCompositionAttribute")) }.ok_or(E_NOTIMPL)?;
    // SAFETY: it takes the window and this structure, known since Windows 10.
    let f = unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, Call>(f) };
    let mut c = Composition { what: 19, data: &mut accent, size: size_of::<Accent>() }; // WCA_ACCENT_POLICY
    unsafe { f(h, &mut c) }.ok()
}

fn set_title(h: HWND, colour: u32) -> windows::core::Result<()> {
    #[cfg(test)]
    tests::note(h, colour);
    unsafe { DwmSetWindowAttribute(h, DWMWA_CAPTION_COLOR, (&raw const colour).cast(), 4) }
}

/// `frames` writes this colour too, so it is said again whenever the window is looked at.
fn paint_title(h: HWND, mark: &Mark) -> Option<Answer> {
    (mark.way == Way::TintDark).then(|| Answer { call: "title bar", result: set_title(h, grey(mark.dark)) })
}

/// Puts one way on a window, or nothing at all when Windows refuses a part of it. Err: it was not even tried.
/// None of this waits for the program, so a window that hangs holds nobody.
pub fn apply(hwnd: i64, way: Way) -> Result<Vec<Answer>, String> {
    let h = sys::hwnd(hwnd);
    if !sys::is_window(h) {
        return Err("This window is gone.".into());
    }
    let before = mark_of(h);
    if before.is_some_and(|m| m.way != way) {
        undo(hwnd);
    }
    let own_bar = before.map_or_else(|| frames::title_bar(h).is_none(), |m| m.own_bar);
    let mark = Mark { way, own_bar, dark: frames::is_dark(h, !own_bar) };
    // No mark, no glass: nobody could find it again after a crash.
    unsafe { SetPropW(h, MARK, Some(HANDLE(std::ptr::without_provenance_mut(mark.pack())))) }
        .map_err(|_| "Windows did not let Mac_into_pc mark this window.")?;
    // ACCENT_ENABLE_ACRYLICBLURBEHIND, and 2: with this colour, a quarter of it
    let accent = Accent { state: 4, flags: 2, colour: 0x4000_0000 | grey(mark.dark), animation: 0 };
    let mut said = vec![Answer { call: "accent", result: set_accent(h, accent) }];
    said.extend(paint_title(h, &mark));
    if said.iter().any(|a| a.result.is_err()) {
        undo(hwnd);
    }
    Ok(said)
}

/// Takes ours off again. Whether there was any.
pub fn undo(hwnd: i64) -> bool {
    let h = sys::hwnd(hwnd);
    let Some(mark) = mark_of(h) else { return false };
    let _ = set_accent(h, Accent::default());
    if mark.way == Way::TintDark {
        let _ = set_title(h, title_back(mark.own_bar, frames::bar_of(hwnd)));
    }
    let _ = unsafe { RemovePropW(h, MARK) };
    true
}

/// Takes ours off, and any accent whoever has put it on. For trials.
pub fn accent_off(hwnd: i64) -> Answer {
    undo(hwnd);
    Answer { call: "accent off", result: set_accent(sys::hwnd(hwnd), Accent::default()) }
}

/// Takes the glass off every window that a Mac_into_pc which is gone has left. Called by the helper after a crash and at each start.
pub fn restore_all() {
    restore(windows_list::top_level());
}

/// How many had a mark.
fn restore(windows: Vec<HWND>) -> usize {
    windows.into_iter().filter(|&h| undo(sys::raw(h))).count()
}

// ---------------------------------------------------------------- following the windows

const CLASS: PCWSTR = w!("MacIntoPcGlassy");
const AGAIN: usize = 1;
/// GUID_POWER_SAVING_STATUS
const BATTERY_SAVER: GUID = GUID::from_u128(0xe00958c0_c213_4ace_ac77_fecced2eeea5);
/// A window that has just opened may still be building its inside, programs follow a new theme a little later, and `frames`
/// writes its own colour of the title bar 300 ms after one. So for a good second every window is looked at again and again.
const BEAT: u32 = 50;
const BEATS: u32 = 24;
/// The window that is told by `look_again`; 0: there is no glass.
static HUB: AtomicI64 = AtomicI64::new(0);
const LOOK: u32 = WM_APP + 1;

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

/// On the screen, and not minimised.
fn is_there(h: HWND) -> bool {
    unsafe { IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() }
}

struct Glazier {
    hub: HWND,
    /// Only these, which are ours, and this way (the tests).
    only: Option<(Vec<i64>, Way)>,
    glass_now: fn() -> bool,
    hooks: Vec<Hook>,
    power: Option<HPOWERNOTIFY>,
    /// Tells when the window in front becomes full screen. On its thread only: the pointer would wake us all the time.
    near: Option<Hook>,
    front: HWND,
    front_full: bool,
    /// Every window of a class in the table that was seen so far.
    known: HashSet<i64>,
    beats: u32,
    /// Windows said no to these. Asked again only after a new theme.
    refused: HashSet<i64>,
    _px: sys::PhysicalPixels,
}

impl Glazier {
    fn new(only: Option<(Vec<i64>, Way)>, glass_now: fn() -> bool) -> Result<Glazier, String> {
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
        let whose = if only.is_some() { (unsafe { GetCurrentProcessId() }, 0) } else { (0, 0) };
        let power = unsafe { RegisterPowerSettingNotification(HANDLE(hub.0), &BATTERY_SAVER, DEVICE_NOTIFY_WINDOW_HANDLE) }.ok();
        let mut g = Glazier {
            hub, only, glass_now, hooks: Vec::new(), power, near: None, front: HWND::default(), front_full: false, known: HashSet::new(),
            beats: 0, refused: HashSet::new(), _px: px,
        };
        for event in [EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EVENT_OBJECT_SHOW, EVENT_OBJECT_UNCLOAKED] {
            g.hooks.push(hook(event, whose)?);
        }
        for h in g.all() {
            g.look_at(h, false);
        }
        g.turn_front();
        g.stir(); // for those that were still opening
        HUB.store(sys::raw(hub), Ordering::SeqCst);
        Ok(g)
    }

    fn all(&self) -> Vec<HWND> {
        match &self.only {
            Some((only, _)) => only.iter().map(|&h| sys::hwnd(h)).filter(|&h| sys::is_window(h)).collect(),
            None => windows_list::top_level(),
        }
    }

    /// Cheap, and no for nearly every window there is.
    fn may_have(&self, h: HWND) -> bool {
        match &self.only {
            Some((only, _)) => only.contains(&sys::raw(h)),
            None => TABLE.iter().any(|(class, _)| *class == sys::class_name(h)),
        }
    }

    /// None for a minimised window too: it has no inside to judge by.
    fn wanted(&self, h: HWND) -> Option<Way> {
        match &self.only {
            Some((_, way)) => Some(*way),
            None => is_there(h).then(|| choose(TABLE, &see(h))).flatten(),
        }
    }

    /// `anew`: say everything again, DWM or the program may have forgotten it.
    fn look_at(&mut self, h: HWND, anew: bool) {
        if !self.may_have(h) {
            return;
        }
        let raw = sys::raw(h);
        self.known.insert(raw);
        if folders::is_veiled(raw) {
            // Nobody may see it yet, and its glass would show. The beats go on until it can be seen, two seconds at most.
            self.beats = BEATS;
            return;
        }
        if !(self.glass_now)() {
            undo(raw);
            return;
        }
        let Some(way) = self.wanted(h) else {
            // A hidden or minimised window keeps its glass: it comes back with it.
            if is_there(h) {
                undo(raw);
            }
            return;
        };
        let same = mark_of(h).filter(|m| m.way == way && m.dark == frames::is_dark(h, !m.own_bar));
        if let Some(mark) = same.filter(|_| !anew) {
            paint_title(h, &mark);
        } else if !self.refused.contains(&raw) && apply(raw, way).is_ok_and(|said| said.iter().any(|a| a.result.is_err())) {
            self.refused.insert(raw);
        }
    }

    fn look_at_known(&mut self, anew: bool) {
        self.known.retain(|&h| sys::is_window(sys::hwnd(h)));
        self.known.clone().into_iter().for_each(|h| self.look_at(sys::hwnd(h), anew));
    }

    fn stir(&mut self) {
        self.beats = BEATS;
        unsafe { SetTimer(Some(self.hub), AGAIN, BEAT, None) };
    }

    fn turn_front(&mut self) {
        let h = unsafe { GetForegroundWindow() };
        if h == self.front {
            return;
        }
        self.front = h;
        self.front_full = frames::fills_screen(h);
        self.near = self.may_have(h).then(|| hook(EVENT_OBJECT_LOCATIONCHANGE, sys::window_ids(h)).ok()).flatten();
        self.look_at(h, false);
    }

    fn on_event(&mut self, event: u32, h: HWND) {
        if event == EVENT_OBJECT_LOCATIONCHANGE {
            if self.front == h && frames::fills_screen(h) != self.front_full {
                self.front_full = !self.front_full;
                self.look_at(h, false);
            }
            return;
        }
        if event == EVENT_SYSTEM_FOREGROUND {
            self.turn_front();
        }
        // Most of these are buttons, menus and tooltips.
        if self.may_have(h) && unsafe { GetAncestor(h, GA_ROOT) } == h {
            self.look_at(h, false);
            self.stir();
        }
    }

    fn on(&mut self, msg: u32) {
        if msg == WM_TIMER {
            self.beats = self.beats.saturating_sub(1);
            if self.beats == 0 {
                let _ = unsafe { KillTimer(Some(self.hub), AGAIN) };
            }
            self.look_at_known(self.beats == 0);
        } else {
            // Theme, contrast, transparency, battery saver, or a new start of DWM.
            self.refused.clear();
            self.look_at_known(msg == WM_DWMCOMPOSITIONCHANGED);
            self.stir();
        }
    }
}

impl Drop for Glazier {
    fn drop(&mut self) {
        let _ = HUB.compare_exchange(sys::raw(self.hub), 0, Ordering::SeqCst, Ordering::SeqCst);
        self.near = None;
        self.hooks.clear();
        if let Some(p) = self.power.take() {
            let _ = unsafe { UnregisterPowerSettingNotification(p) };
        }
        restore(self.all());
        let _ = unsafe { DestroyWindow(self.hub) };
    }
}

thread_local! {
    static GLAZIER: RefCell<Option<Glazier>> = const { RefCell::new(None) };
}

/// A panic must not leave a callback: it would end the whole program.
fn with_glazier(run: impl FnOnce(&mut Glazier)) {
    let _ = GLAZIER.try_with(|g| {
        if let Ok(mut g) = g.try_borrow_mut() {
            if let Some(g) = g.as_mut() {
                let _ = catch_unwind(AssertUnwindSafe(|| run(g)));
            }
        }
    });
}

unsafe extern "system" fn on_win_event(_: HWINEVENTHOOK, event: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object == OBJID_WINDOW.0 && child == CHILDID_SELF as i32 && !h.is_invalid() {
        with_glazier(|g| g.on_event(event, h));
    }
}

unsafe extern "system" fn on_message(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        LOOK | WM_TIMER | WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DWMCOMPOSITIONCHANGED | WM_DWMCOLORIZATIONCOLORCHANGED => {
            with_glazier(|g| g.on(msg));
            LRESULT(0)
        }
        WM_POWERBROADCAST => {
            if matches!(wp.0 as u32, PBT_APMPOWERSTATUSCHANGE | PBT_POWERSETTINGCHANGE) {
                with_glazier(|g| g.on(msg));
            }
            LRESULT(1)
        }
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

struct Guard;
impl Drop for Guard {
    fn drop(&mut self) {
        // Taken out first: destroying the window calls on_message.
        let glazier = GLAZIER.try_with(|g| g.try_borrow_mut().ok().and_then(|mut g| g.take())).ok().flatten();
        drop(glazier);
    }
}

/// Drop to give the windows their ground back.
pub struct Glassy(pump::Stop);
impl Drop for Glassy {
    fn drop(&mut self) {
        (self.0)();
    }
}

pub fn start() -> Result<Glassy, String> {
    begin(None, glass_now)
}

/// Something else has changed windows, `frames` for one: the glass is looked after for the next second.
pub fn look_again() {
    let hub = HUB.load(Ordering::SeqCst);
    if hub != 0 {
        let _ = unsafe { PostMessageW(Some(sys::hwnd(hub)), LOOK, WPARAM(0), LPARAM(0)) };
    }
}

fn begin(only: Option<(Vec<i64>, Way)>, glass_now: fn() -> bool) -> Result<Glassy, String> {
    let stop = pump::spawn("mac_into_pc glassy", move || {
        GLAZIER.set(Some(Glazier::new(only, glass_now)?));
        Ok(Guard)
    })?;
    Ok(Glassy(stop))
}

// ---------------------------------------------------------------- for trials

/// What we have put on a window. Windows does not tell the accent and the colour of the title bar.
pub fn describe(hwnd: i64) -> String {
    mark_of(sys::hwnd(hwnd)).map_or("nothing of ours".into(), |m| format!("{m:?}"))
}

/// What the rules see in a window, and whether they would let it have glass if its class were in the table. A frame whose app
/// is asleep passes: here somebody has named the window by hand.
pub fn judge(hwnd: i64) -> (bool, String) {
    let _px = sys::PhysicalPixels::enter();
    let seen = see(sys::hwnd(hwnd));
    let trial = Seen { of_windows: seen.of_windows.or(Some(seen.class == APP_FRAME)), ..seen.clone() };
    (choose(&[(&seen.class, Way::Tint)], &trial).is_some(), format!("{seen:?}, glass now {}", glass_now()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lights::{dwm, style};
    use std::sync::{mpsc, Mutex};
    use std::time::{Duration, Instant};
    use windows::Win32::Graphics::Dwm::{DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE};
    use windows::Win32::UI::Accessibility::NotifyWinEvent;

    /// Every colour a title bar was given, because Windows does not tell it.
    static TITLES: Mutex<Vec<(i64, u32, Instant)>> = Mutex::new(Vec::new());
    pub(super) fn note(h: HWND, colour: u32) {
        TITLES.lock().expect("titles").push((sys::raw(h), colour, Instant::now()));
    }
    fn titles(h: HWND) -> Vec<(u32, Instant)> {
        TITLES.lock().expect("titles").iter().filter(|t| t.0 == sys::raw(h)).map(|t| (t.1, t.2)).collect()
    }
    fn title(h: HWND) -> Option<u32> {
        titles(h).last().map(|t| t.0)
    }

    /// What Windows does tell.
    fn state(h: HWND) -> (Option<u32>, Option<u32>, u32, isize, Option<Mark>) {
        let ex = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) };
        (dwm(h, DWMWA_SYSTEMBACKDROP_TYPE), dwm(h, DWMWA_USE_IMMERSIVE_DARK_MODE), style(h), ex, mark_of(h))
    }

    fn set_dark(h: HWND, dark: bool) {
        let v = BOOL::from(dark);
        unsafe { DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const v).cast(), 4) }.expect("a theme of its own");
    }

    unsafe extern "system" fn test_window(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if msg == WM_APP {
            std::thread::sleep(Duration::from_millis(wp.0 as u64)); // hangs
        }
        unsafe { DefWindowProcW(h, msg, wp, lp) }
    }

    struct Gone(HWND);
    impl Drop for Gone {
        fn drop(&mut self) {
            let _ = unsafe { DestroyWindow(self.0) };
        }
    }

    /// A window of the test that is never shown, on a thread of its own as every window of another program is.
    struct Own(HWND, pump::Stop);
    impl Own {
        fn new(own_bar: bool) -> Own {
            let (tx, rx) = mpsc::channel();
            let stop = pump::spawn("glass test window", move || {
                let h = unsafe {
                    let instance: HINSTANCE = GetModuleHandleW(None).expect("a module").into();
                    let name = w!("MacIntoPcGlassTest");
                    let class = WNDCLASSW { lpfnWndProc: Some(test_window), hInstance: instance, lpszClassName: name, ..Default::default() };
                    RegisterClassW(&class);
                    let style = if own_bar { WS_POPUP | WS_THICKFRAME } else { WS_OVERLAPPEDWINDOW };
                    CreateWindowExW(WINDOW_EX_STYLE(0), name, w!(""), style, 50, 50, 600, 400, None, None, Some(instance), None)
                }
                .expect("a hidden window");
                tx.send(sys::raw(h)).expect("told");
                Ok(Gone(h))
            })
            .expect("a thread");
            Own(sys::hwnd(rx.recv().expect("a window")), stop)
        }
        fn raw(&self) -> i64 {
            sys::raw(self.0)
        }
    }
    impl Drop for Own {
        fn drop(&mut self) {
            (self.1)();
        }
    }

    /// How long until it is so. Fails after a second.
    fn until(what: &str, so: impl Fn() -> bool) -> Duration {
        let begin = Instant::now();
        while !so() {
            assert!(begin.elapsed() < Duration::from_secs(1), "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
        println!("{what} after {:?}", begin.elapsed());
        begin.elapsed()
    }

    fn seen(class: &str) -> Seen {
        Seen { class: class.into(), of_windows: Some(true), dressable: true, full_screen: false, pictures: false }
    }

    // `start` is never called here: it would change the Explorer windows of the user.
    #[test]
    fn only_explorer_and_nothing_that_is_excluded() {
        assert_eq!(TABLE, [("CabinetWClass", Way::TintDark)]);
        let pick = |s: Seen| choose(TABLE, &s);
        assert_eq!(pick(seen("CabinetWClass")), Some(Way::TintDark));
        for other in [
            APP_FRAME, "#32770", "Notepad", "CASCADIA_HOSTING_WINDOW_CLASS", "UnityWndClass", "UnrealWindow", "Chrome_WidgetWin_1",
            "MozillaWindowClass", "TscShellContainerClass", "", "cabinetwclass",
        ] {
            assert_eq!(pick(seen(other)), None, "{other}");
        }
        let explorer = || seen("CabinetWClass");
        assert_eq!(pick(Seen { of_windows: Some(false), ..explorer() }), None, "browser, player, game, remote desktop");
        assert_eq!(pick(Seen { of_windows: None, ..explorer() }), None, "nobody knows whose it is");
        assert_eq!(pick(Seen { dressable: false, ..explorer() }), None, "administrator, tool window, ours");
        assert_eq!(pick(Seen { full_screen: true, ..explorer() }), None);
        assert_eq!(pick(Seen { pictures: true, ..explorer() }), None, "video or 3D");
    }

    #[test]
    fn which_programs_are_windows_itself() {
        let ours = |exe: &str| of_windows(exe, "c:\\windows\\");
        assert!(ours("C:\\Windows\\explorer.exe") && ours("C:\\WINDOWS\\System32\\notepad.exe"));
        assert!(ours("C:\\Windows\\ImmersiveControlPanel\\SystemSettings.exe"));
        assert!(ours("C:\\Program Files\\WindowsApps\\Microsoft.WindowsNotepad_11.2_x64__8wekyb3d8bbwe\\Notepad\\Notepad.exe"));
        assert!(ours("D:\\WindowsApps\\Microsoft.WindowsTerminal_1.2_x64__8wekyb3d8bbwe\\WindowsTerminal.exe"));
        assert!(ours("C:\\Program Files\\WindowsApps\\Microsoft.WindowsCalculator_11.2_x64__8wekyb3d8bbwe\\CalculatorApp.exe"));
        for no in [
            "", "C:\\Windows\\System32\\mstsc.exe", "C:\\Windows\\System32\\ApplicationFrameHost.exe", "C:\\Windows\\System32\\Magnify.exe",
            "C:\\Windows\\SystemApps\\Microsoft.MicrosoftEdge_8wekyb3d8bbwe\\MicrosoftEdge.exe", "C:\\Program Files\\Mozilla Firefox\\firefox.exe",
            "C:\\Program Files (x86)\\Steam\\steamapps\\common\\Game\\Game.exe", "C:\\Windows2\\a.exe",
            "C:\\Program Files\\WindowsApps\\Microsoft.ZuneVideo_10_x64__8wekyb3d8bbwe\\Video.UI.exe",
            "C:\\Program Files\\WindowsApps\\Microsoft.MinecraftUWP_1_x64__8wekyb3d8bbwe\\Minecraft.Windows.exe",
        ] {
            assert!(!ours(no), "{no}");
        }
        assert!(is_picture("Intermediate D3D Window") && is_picture("VideoRenderer") && is_picture("Chrome_RenderWidgetHostHWND"));
        assert!(!is_picture("DirectUIHWND") && !is_picture("Edit") && !is_picture("Microsoft.UI.Content.DesktopChildSiteBridge"));
    }

    #[test]
    fn no_glass_when_windows_shows_none() {
        assert!(glass_time(true, false, false));
        assert!(!glass_time(false, false, false) && !glass_time(true, true, false) && !glass_time(true, false, true));
    }

    #[test]
    fn names_marks_and_colours() {
        for way in Way::ALL {
            assert_eq!(Way::named(way.name()), Some(way));
            for (dark, own_bar) in [(false, false), (false, true), (true, false), (true, true)] {
                let mark = Mark { way, dark, own_bar };
                assert_eq!(Mark::unpack(mark.pack()), Some(mark));
            }
        }
        assert_eq!((Mark::unpack(0), Way::named("both-a")), (None, None));
        assert_eq!(title_back(true, None), COLOUR_NONE, "Explorer");
        assert_eq!(title_back(true, Some(true)), COLOUR_NONE);
        assert_eq!(title_back(false, None), COLOUR_DEFAULT);
        assert_eq!((title_back(false, Some(true)), title_back(false, Some(false))), (0x1e1e1e, 0xffffff), "the colour of frames");
    }

    #[test]
    fn every_way_leaves_a_window_as_it_was() {
        for (own_bar, back) in [(true, COLOUR_NONE), (false, COLOUR_DEFAULT)] {
            let own = Own::new(own_bar);
            for dark in [true, false] {
                set_dark(own.0, dark);
                let before = state(own.0);
                for way in Way::ALL {
                    let said = apply(own.raw(), way).expect("tried");
                    assert!(said.iter().all(|a| a.result.is_ok()), "{said:?}");
                    let mark = mark_of(own.0).expect("a mark");
                    assert_eq!((mark.way, mark.own_bar), (way, own_bar));
                    if way == Way::TintDark {
                        assert_eq!(title(own.0), Some(grey(mark.dark)));
                    }
                    assert!(undo(own.raw()) && !undo(own.raw()));
                    assert_eq!(state(own.0), before, "{way:?}");
                }
                assert_eq!(title(own.0), Some(back));
            }
            // From one way to the other nothing of the first stays.
            apply(own.raw(), Way::TintDark).expect("tried");
            apply(own.raw(), Way::Tint).expect("tried");
            assert_eq!(title(own.0), Some(back));
            assert!(accent_off(own.raw()).result.is_ok() && mark_of(own.0).is_none());
        }
    }

    /// The other side of the next test: a second process. Works only on the window it is told.
    #[test]
    #[ignore = "started by the test after it"]
    fn second_process() {
        let Ok(job) = std::env::var("MAC_INTO_PC_GLASS_TEST") else { return };
        let (raw, back) = job.split_once(' ').expect("a job");
        let h = sys::hwnd(raw.parse().expect("a window"));
        assert_eq!(restore(vec![h]), 1);
        assert_eq!(title(h), Some(back.parse().expect("a colour")));
    }

    #[test]
    fn marked_windows_only_and_from_another_process() {
        let (explorer, normal, plain) = (Own::new(true), Own::new(false), Own::new(true));
        // What restore_all goes through. It is not called itself: it would take the glass off the windows of the user.
        let all = windows_list::top_level();
        assert!([&explorer, &normal, &plain].iter().all(|o| all.contains(&o.0)));
        let before = [&explorer, &normal, &plain].map(|o| state(o.0));
        apply(explorer.raw(), Way::TintDark).expect("tried");
        apply(normal.raw(), Way::Tint).expect("tried");
        assert_eq!(restore(vec![plain.0, explorer.0, normal.0]), 2);
        assert!(titles(plain.0).is_empty(), "never touched");

        for (own, back) in [(&explorer, COLOUR_NONE), (&normal, COLOUR_DEFAULT)] {
            apply(own.raw(), Way::TintDark).expect("tried");
            let run = std::process::Command::new(std::env::current_exe().expect("this program"))
                .args(["--exact", "glassy::tests::second_process", "--ignored"])
                .env("MAC_INTO_PC_GLASS_TEST", format!("{} {back}", own.raw()))
                .output()
                .expect("a second process");
            let said = String::from_utf8_lossy(&run.stdout).into_owned();
            assert!(run.status.success() && said.contains("1 passed"), "{said}");
        }
        assert_eq!([&explorer, &normal, &plain].map(|o| state(o.0)), before);
    }

    #[test]
    fn a_window_that_hangs_holds_nobody() {
        let own = Own::new(true);
        let before = state(own.0);
        unsafe { PostMessageW(Some(own.0), WM_APP, WPARAM(1500), LPARAM(0)) }.expect("posted");
        std::thread::sleep(Duration::from_millis(50));
        for way in Way::ALL {
            let begin = Instant::now();
            assert!(apply(own.raw(), way).expect("tried").iter().all(|a| a.result.is_ok()) && undo(own.raw()));
            println!("{way:?} on and off a window that hangs: {:?}", begin.elapsed());
            assert!(begin.elapsed() < Duration::from_millis(300));
            assert_eq!(state(own.0), before);
        }
    }

    #[test]
    fn a_new_window_and_a_new_theme_within_300_ms_and_the_last_word_over_frames() {
        const SOON: Duration = Duration::from_millis(300);
        let own = Own::new(false);
        let (h, raw) = (own.0, own.raw());
        set_dark(h, true);
        let frames = frames::start_on(&[raw]).expect("frames start");
        let glass = begin(Some((vec![raw], Way::TintDark)), || true).expect("starts");
        assert_eq!(title(h), Some(grey(true)));
        std::thread::sleep(Duration::from_millis(1500)); // all beats are over

        undo(raw);
        unsafe { NotifyWinEvent(EVENT_OBJECT_SHOW, h, OBJID_WINDOW.0, CHILDID_SELF as i32) }; // as a window that opens
        assert!(until("a new window has glass", || mark_of(h).is_some()) < SOON);
        std::thread::sleep(Duration::from_millis(1500));

        // As Windows does: `frames` hears of it too. Hubs of other tests in this process follow their own windows only.
        let is_hub = |x: HWND| sys::is_ours(sys::window_ids(x).0) && ["MacIntoPcGlassy", "MacIntoPcFrames"].contains(&sys::class_name(x).as_str());
        for hub in windows_list::top_level().into_iter().filter(|&x| is_hub(x)) {
            let _ = unsafe { PostMessageW(Some(hub), WM_THEMECHANGED, WPARAM(0), LPARAM(0)) };
        }
        std::thread::sleep(Duration::from_millis(100));
        set_dark(h, false); // the program follows a little later than Windows tells
        let begin = Instant::now();
        assert!(until("the glass is light", || mark_of(h).is_some_and(|m| !m.dark) && title(h) == Some(grey(false))) < SOON);
        until("frames has written its own grey", || frames::bar_of(raw) == Some(false));
        std::thread::sleep(Duration::from_millis(500));
        // `frames` writes once, 300 ms after a new theme. Ours is said all the time around that.
        let times: Vec<Duration> = titles(h).iter().filter(|t| t.1 >= begin).map(|t| t.1 - begin).collect();
        let longest = times.windows(2).map(|w| w[1] - w[0]).max().unwrap_or(SOON);
        println!("said {} times, longest wait {longest:?}, last {:?}", times.len(), times.last());
        assert!(longest < SOON && times.last().is_some_and(|t| *t > Duration::from_millis(500)));

        drop(glass);
        assert_eq!(title(h), Some(title_back(false, Some(false))), "back to the grey of frames");
        drop(frames);
    }

    #[test]
    fn a_window_under_a_veil_gets_its_glass_when_it_can_be_seen() {
        let _one = folders::ONE.lock().unwrap_or_else(|e| e.into_inner());
        let own = Own::new(true);
        let (h, raw) = (own.0, own.raw());
        assert!(folders::veil(raw));
        let glass = begin(Some((vec![raw], Way::TintDark)), || true).expect("starts");
        std::thread::sleep(Duration::from_millis(1600)); // longer than all beats
        assert!(folders::is_veiled(raw) && mark_of(h).is_none(), "no glass under a veil");
        folders::lift(raw);
        assert!(until("glass once it can be seen", || mark_of(h).is_some()) < Duration::from_millis(300));
        drop(glass);
    }

    #[test]
    fn follows_what_windows_allows_and_ends_clean() {
        use std::sync::atomic::AtomicBool;
        static ALLOWED: AtomicBool = AtomicBool::new(true);
        let own = Own::new(true);
        let before = state(own.0);
        let mut g = Glazier::new(Some((vec![own.raw()], Way::TintDark)), || ALLOWED.load(Ordering::SeqCst)).expect("a glazier");
        let on = state(own.0);
        assert!(on.4.is_some());
        for (allowed, message) in [(false, WM_POWERBROADCAST), (true, WM_SETTINGCHANGE), (false, WM_SETTINGCHANGE), (true, LOOK)] {
            ALLOWED.store(allowed, Ordering::SeqCst);
            g.on(message);
            assert_eq!(state(own.0), if allowed { on } else { before });
        }
        (0..BEATS).for_each(|_| g.on(WM_TIMER));
        assert_eq!((g.beats, state(own.0)), (0, on));
        drop(g);
        assert_eq!((state(own.0), title(own.0)), (before, Some(COLOUR_NONE)));
    }

    #[test]
    fn a_window_that_dies_in_between_does_no_harm() {
        let own = Own::new(true);
        let (h, raw) = (own.0, own.raw());
        let glass = begin(Some((vec![raw], Way::TintDark)), || true).expect("starts");
        drop(own);
        assert!(!sys::is_window(h) && !undo(raw) && apply(raw, Way::Tint).is_err() && !judge(raw).0);
        drop(glass);
        assert_eq!(restore(vec![h]), 0);
    }
}
