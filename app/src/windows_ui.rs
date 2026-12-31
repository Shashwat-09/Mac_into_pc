//! Making, placing, showing and hiding our windows. All places are physical pixels, those of bars and popups on the primary monitor.
use crate::{backdrop::{self, Glass}, dialogs, native::{self, browser, Word}, settings::{AppsStyle, ControlStyle, Skin, Theme}, small, state::{self, lock, AppState}};
use std::{
    collections::HashMap,
    path::Path,
    sync::{atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::{Relaxed, SeqCst}}, mpsc, Mutex, OnceLock},
    time::{Duration, Instant},
};
use tauri::{
    webview::{NewWindowResponse, PageLoadEvent},
    AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Window, WindowEvent,
};
use vt_files::FileKind;
use vt_win::Rect;
use windows::core::{w, BOOL};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW, DWM_SYSTEMBACKDROP_TYPE, DWMWA_BORDER_COLOR, DWMWA_CLOAK, DWMWA_COLOR_NONE, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND, DWMWINDOWATTRIBUTE,
};
use windows::Win32::Graphics::Gdi::{ClientToScreen, GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Css px.
/// As high as Atlas at rest, like the bar of a MacBook beside its notch.
pub const BAR: f64 = 34.0;
/// The window of the dock: high enough for a fan of nine files. Everything of it but the hot rects lets the mouse through (`mouse.rs`).
const DOCK: f64 = 760.0;
const PANEL: f64 = 352.0;
/// Menus are narrower. Same values as in ui/panel.js.
fn panel_width(view: &str, style: ControlStyle) -> f64 {
    match view {
        "logo" | "file" | "edit" | "view" | "go" | "help" => 244.0,
        "window" => 446.0, // with room for its second menu
        "tray" | "app" => 280.0,
        "notes" => 344.0,
        "control" | "today" | "weather" => match style { ControlStyle::Mac => 292.0, ControlStyle::Horizon => 360.0, _ => 316.0 },
        _ => PANEL,
    }
}
const PANELS: [&str; 13] = ["logo", "app", "file", "edit", "view", "go", "window", "help", "control", "today", "weather", "tray", "notes"];
const SEARCH: f64 = 520.0;
/// The Apps window, and a banner. One line of apps is ROW high.
const APPS: (f64, f64) = (844.0, 616.0);
const ROW: f64 = 102.0;
const BANNER: f64 = 344.0;
/// Around the glass sheet of a popup, inside its window: room for the shadow. Above only what separates it from the menu bar,
/// so that the menu bar stays free. Same values in popup.css.
const SIDE: f64 = 30.0;
const UNDER: f64 = 44.0;
/// How far around a popup the glass looks.
const LOOK: f64 = 48.0;
/// A popup fades out before its window goes; same as in popup.css.
const FADE: Duration = Duration::from_millis(130);
/// Between a popup and the menu bar, and between a popup and the edge of the screen.
const GAP: f64 = 6.0;
const EDGE: f64 = 8.0;
const SETTINGS: (f64, f64) = (740.0, 690.0);
const FINDER: (f64, f64) = (934.0, 598.0);
const SETTINGS_LEAST: (f64, f64) = (560.0, 420.0);
/// Quick Look around its file: the head, and the frame at the three other sides. Same values in quicklook.css.
const HEADER: f64 = 38.0;
const RIM: f64 = 4.0;
/// The longest wait for the page of a new window.
const LOADS: Duration = Duration::from_millis(700);
/// A click that closes a popup by taking its focus also reaches the button that opened it.
const SAME_CLICK: Duration = Duration::from_millis(250);

pub fn px(css: f64, scale: f64) -> i32 { (css * scale).round() as i32 }

/// Css px the dock takes at the bottom of the screen, for everybody who keeps its place free: the plate (74 at an icon size of 54,
/// `HIGH` in ui/dock.js), 5 under it and one of air.
pub fn shelf(icon_size: u32) -> f64 { f64::from(icon_size) * 74.0 / 54.0 + 6.0 }

// ---------- places ----------
fn menubar_place(m: Rect, k: f64, top: i32) -> Rect { Rect { y: top, h: px(BAR, k), ..m } }
/// Never over the menu bar: a window as large as the screen counts as a full-screen program in Windows.
fn dock_place(m: Rect, k: f64, bottom: i32) -> Rect { let h = px(DOCK, k).min(bottom - m.y - px(BAR, k)); Rect { y: bottom - h, h, ..m } }

/// Top of the menu bar and bottom of the dock. The Windows taskbar counts only while it is visible, not auto-hiding and
/// along a whole edge: at the bottom the dock stands on it, at the top the menu bar hangs under it. Else the monitor's
/// edges. Never the work area, which our own reserved strips change.
fn bar_edges(m: Rect, taskbar: Option<Rect>, autohide: bool) -> (i32, i32) {
    let (top, bottom) = (m.y, m.y + m.h);
    let Some(t) = taskbar.filter(|t| !autohide && t.x <= m.x && t.x + t.w >= m.x + m.w) else { return (top, bottom) };
    if (t.y + t.h - bottom).abs() <= 2 && t.y > m.y + m.h / 2 {
        (top, t.y)
    } else if (t.y - top).abs() <= 2 && t.y + t.h < m.y + m.h / 2 {
        (t.y + t.h, bottom)
    } else {
        (top, bottom)
    }
}

/// Our own pages, and the file in quick look inside its frame. Nothing else: no dropped files, no links.
pub fn allowed(url: &tauri::Url) -> bool {
    match (url.scheme(), url.host_str()) {
        ("http" | "https", Some("tauri.localhost")) | ("tauri", Some("localhost")) => true,
        ("http", Some("vt.localhost")) => url.path() == "/file",
        _ => false,
    }
}

/// The window around a sheet.
fn around(s: Rect, k: f64) -> Rect { let (side, top) = (px(SIDE, k), px(GAP, k)); Rect { x: s.x - side, y: s.y - top, w: s.w + 2 * side, h: s.h + top + px(UNDER, k) } }

/// Where the sheet goes. `x`: css px from the left edge of the menu bar; `w`, `h`: physical. `room`: the work area, so as not to cover a taskbar.
/// Menus hang right under the menu bar; what floats freely keeps its distance from it and from the edge, as on the Mac.
fn panel_place(m: Rect, room: Rect, k: f64, view: &str, x: f64, w: i32, h: i32) -> Rect {
    let (side, gap) = if matches!(view, "control" | "today" | "weather" | "notes") { (14.0, 12.0) } else { (5.0, 2.0) };
    let (edge, y) = (px(side, k), (m.y + px(BAR + gap, k)).max(room.y + px(gap, k)));
    let h = h.min(room.y + room.h - edge - y);
    Rect { x: (m.x + px(x, k)).min(room.x + room.w - w - edge).max(room.x + edge), y, w, h }
}
fn search_place(m: Rect, room: Rect, k: f64, w: i32, h: i32) -> Rect {
    let edge = px(EDGE, k);
    let y = (m.y + (m.h as f64 * 0.16).round() as i32).max(room.y + edge);
    let x = (m.x + (m.w - w) / 2).min(room.x + room.w - w - edge).max(room.x + edge);
    Rect { x, y, w, h: h.min(room.y + room.h - edge - y) }
}
/// The size it has on the Mac, but at most 58 % of the screen's width and 62 % of its height: lower by whole lines, so that the last one is always cut
/// at the same place (ui/apps.js counts the width in the same way). Its top is a little higher than that of the search, as on the Mac.
fn apps_place(m: Rect, room: Rect, k: f64) -> Rect {
    let (wide, high) = (m.w as f64 / k, m.h as f64 / k);
    let (w, h) = (APPS.0.min((0.58 * wide).floor()), APPS.1 - ROW * ((APPS.1 - 0.62 * high).max(0.0) / ROW).ceil().min(3.0));
    let y = (m.y + (m.h as f64 * 0.157).round() as i32).max(room.y + px(EDGE, k));
    Rect { y, ..search_place(m, room, k, px(w, k), px(h, k)) }
}
/// Under the menu bar at the right edge.
fn banner_place(m: Rect, room: Rect, k: f64, w: i32, h: i32) -> Rect {
    let gap = px(12.0, k);
    Rect { x: m.x + m.w - w - gap, y: (m.y + px(BAR, k)).max(room.y) + gap, w, h: h.min(room.h / 2) }
}
pub fn centred(area: Rect, w: i32, h: i32) -> Rect {
    let (w, h) = (w.min(area.w), h.min(area.h));
    Rect { x: area.x + (area.w - w) / 2, y: area.y + (area.h - h) / 2, w, h }
}
/// 70% of the work area for pictures, film and PDF; a picture gives the window its own shape.
fn quicklook_place(area: Rect, k: f64, kind: FileKind, picture: Option<(u32, u32)>) -> Rect {
    if !matches!(kind, FileKind::Image | FileKind::Video | FileKind::Pdf) { return centred(area, px(760.0, k), px(560.0, k)); }
    let (sides, head) = (px(2.0 * RIM, k), px(HEADER + RIM, k));
    let (max_w, max_h) = (area.w as f64 * 0.7 - sides as f64, area.h as f64 * 0.7 - head as f64);
    let (w, h) = match picture {
        Some((w, h)) if w > 0 && h > 0 => {
            let fit = (max_w / w as f64).min(max_h / h as f64);
            (w as f64 * fit, h as f64 * fit)
        }
        _ => (max_w, max_h),
    };
    centred(area, (w.round() as i32 + sides).max(px(420.0, k)), h.round() as i32 + head)
}

/// The primary monitor without taskbars and reserved bars.
pub fn work_area(st: &AppState) -> Rect {
    let mut r = RECT::default();
    let ok = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&raw mut r).cast()), Default::default()) }.is_ok();
    if ok && r.right > r.left && r.bottom > r.top { Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top } } else { lock(&st.monitor).0 }
}

pub fn hwnd(w: &WebviewWindow) -> Option<HWND> { w.hwnd().ok().filter(|h| !h.is_invalid()) }

/// The window of the menu bar, the dock, the desktop, the wallpaper, the volume sheet or the app switcher, whether it is drawn here or by a
/// page. For a page the thread of the windows answers, so nobody may hold a lock that it waits for.
pub fn part(app: &AppHandle, label: &str) -> Option<HWND> {
    if native::has(label) { native::window(label) } else { app.get_webview_window(label).as_ref().and_then(hwnd) }
}
/// Our own desktop. While the widgets are edited its old page lies over the one that is drawn here.
pub fn is_desktop(app: &AppHandle, h: HWND) -> bool {
    part(app, "desktop") == Some(h) || (native::has("desktop") && app.get_webview_window("desktop").as_ref().and_then(hwnd) == Some(h))
}

/// Screen rectangle of what the page fills, without the invisible border around a window with a shadow.
pub fn client(h: HWND) -> Option<Rect> {
    let (mut c, mut o) = (RECT::default(), POINT::default());
    unsafe { (GetClientRect(h, &mut c).is_ok() && ClientToScreen(h, &mut o).as_bool()).then_some(Rect { x: o.x, y: o.y, w: c.right, h: c.bottom }) }
}

/// Put the visible part of the window exactly on `to`, without activating it.
pub fn place(w: &WebviewWindow, to: Rect) {
    let Some(h) = hwnd(w) else { return };
    let mut outer = RECT::default();
    if unsafe { GetWindowRect(h, &mut outer) }.is_err() { return; }
    let Some(c) = client(h) else { return };
    let (more_w, more_h) = (outer.right - outer.left - c.w, outer.bottom - outer.top - c.h);
    let r = unsafe { SetWindowPos(h, None, to.x - (c.x - outer.left), to.y - (c.y - outer.top), to.w + more_w, to.h + more_h, SWP_NOZORDER | SWP_NOACTIVATE) };
    if let Err(e) = r { state::log(&format!("{} could not be placed: {e}", w.label())); }
}

/// One placing at a time; whoever comes last reads the newest monitor and taskbar, so the newest position wins. It is held while waiting
/// for the main thread, so that one never waits for it.
static PLACING: Mutex<()> = Mutex::new(());

/// Not on the main thread.
pub fn place_bars(app: &AppHandle) {
    let _one = lock(&PLACING);
    put_bars(app);
}
fn put_bars(app: &AppHandle) {
    let st = app.state::<AppState>();
    let (m, k) = *lock(&st.monitor);
    let (bar, autohide) = vt_win::taskbar::visible_place().map_or((None, false), |(r, hides)| (Some(r), hides));
    let (top, bottom) = bar_edges(m, bar, autohide);
    let places = [menubar_place(m, k, top), dock_place(m, k, bottom)];
    {
        let mut mouse = lock(&st.mouse);
        for (bar, p) in mouse.bars.iter_mut().zip(places) { bar.place = p; }
    }
    for (label, p) in ["menubar", "dock"].into_iter().zip(places) {
        if native::tell(label, Word::Place { area: p, scale: k }) { continue; }
        if let Some(w) = app.get_webview_window(label) { place(&w, p); }
    }
    native::corner::place(m, work_area(&st), bottom, k);
}

/// For full-screen windows. The bars never take the focus, see `bar_proc`.
pub fn show_bars(app: &AppHandle, show: bool) {
    for label in ["menubar", "dock"] {
        if native::tell(label, Word::Show(show)) { continue; }
        if let Some(w) = app.get_webview_window(label) { let _ = if show { w.show() } else { w.hide() }; }
    }
    native::corner::bars(show);
}

// ---------- making windows ----------
fn is_bar(label: &str) -> bool { matches!(label, "menubar" | "dock") }
/// Windows with a shadow from Windows; their page draws the frame (window.css). The others draw everything themselves.
fn framed(label: &str) -> bool { matches!(label, "quicklook" | "settings") || is_finder(label) || small::is_small(label) }
/// "finder-1", "finder-2": real windows, as many as the user wants.
pub fn is_finder(label: &str) -> bool { label.starts_with("finder-") }

/// For `bar_proc`, which Windows calls without any context.
static APP: OnceLock<AppHandle> = OnceLock::new();
/// The message Explorer sends to every window when it has (re)started its taskbar.
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

/// The banner comes up while the user is typing elsewhere: it never takes the focus, whoever shows it.
unsafe extern "system" fn banner_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match msg {
        WM_STYLECHANGING if wp.0 as i32 == GWL_EXSTYLE.0 && lp.0 != 0 => {
            let s = &mut *(lp.0 as *mut STYLESTRUCT);
            s.styleNew = (s.styleNew | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) & !WS_EX_APPWINDOW.0;
        }
        WM_WINDOWPOSCHANGING if lp.0 != 0 => (*(lp.0 as *mut WINDOWPOS)).flags |= SWP_NOACTIVATE,
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize), // a click works, the keyboard stays where it is
        _ => {}
    }
    DefSubclassProc(h, msg, wp, lp)
}

/// tao writes all window styles anew with every small change, so the styles of the bars are kept here, where Windows asks.
unsafe extern "system" fn bar_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match msg {
        WM_STYLECHANGING if wp.0 as i32 == GWL_EXSTYLE.0 && lp.0 != 0 => {
            let s = &mut *(lp.0 as *mut STYLESTRUCT);
            s.styleNew = (s.styleNew | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) & !WS_EX_APPWINDOW.0;
        }
        WM_WINDOWPOSCHANGING if lp.0 != 0 => (*(lp.0 as *mut WINDOWPOS)).flags |= SWP_NOACTIVATE,
        WM_GETMINMAXINFO if lp.0 != 0 => {
            // Windows does not like windows as low as a menu bar.
            let r = DefSubclassProc(h, msg, wp, lp);
            (*(lp.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: 1, y: 1 };
            return r;
        }
        _ => bar_hears(msg, wp, lp),
    }
    DefSubclassProc(h, msg, wp, lp)
}

/// What Windows tells every window and only the bars listen to. Also for those that are drawn here, see `native::bar_message`.
pub fn bar_hears(msg: u32, wp: WPARAM, _lp: LPARAM) {
    match msg {
        WM_ENDSESSION if wp.0 != 0 => state::session_ends(), // signing out: nobody will call quit()
        WM_ENDSESSION => if let Some(app) = APP.get() { crate::revive::look_after(app); }, // not after all
        // The taskbar moved, changed size or came and went: the dock stands on it.
        WM_SETTINGCHANGE if wp.0 == SPI_SETWORKAREA.0 as usize => {
            if let Some(app) = APP.get() {
                let app = app.clone();
                crate::background::aside(move || place_bars(&app));
            }
        }
        // Explorer restarted: our reserved space is gone and its taskbar is back.
        m if m != 0 && m == TASKBAR_CREATED.load(Relaxed) => {
            if let Some(app) = APP.get() { state::apply_again(app); }
        }
        _ => {}
    }
}

pub fn attribute<T>(h: HWND, what: DWMWINDOWATTRIBUTE, value: T) {
    let _ = unsafe { DwmSetWindowAttribute(h, what, (&raw const value).cast(), size_of::<T>() as u32) };
}

/// Make a window, hidden. Blocks until it exists: from setup or a worker thread, never from an event on the UI thread.
pub fn create(app: &AppHandle, label: &str) -> tauri::Result<WebviewWindow> {
    let _page = browser::making();
    in_three_tries(|| make(app, label), || app.get_webview_window(label).is_some())
}
/// A browser that is just starting or ending may refuse a page. `there`: the window is there all the same, and its name is taken.
fn in_three_tries<T>(mut make: impl FnMut() -> tauri::Result<T>, there: impl Fn() -> bool) -> tauri::Result<T> {
    for _ in 0..2 {
        match make() {
            Err(e) if !there() => state::log(&format!("a window did not open, once more: {e}")),
            done => return done,
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    make()
}
fn make(app: &AppHandle, label: &str) -> tauri::Result<WebviewWindow> {
    let st = app.state::<AppState>();
    let bar = is_bar(label);
    let popup = matches!(label, "panel" | "search" | "apps" | "banner");
    let (title, w, h) = match label {
        "menubar" => ("Mac_into_pc menu bar", 800.0, BAR),
        "dock" => ("Mac_into_pc dock", 800.0, DOCK),
        "panel" => ("Mac_into_pc panel", PANEL + 2.0 * SIDE, 420.0),
        "search" => ("Mac_into_pc search", SEARCH + 2.0 * SIDE, 133.0),
        "launchpad" => ("Mac_into_pc launchpad", 800.0, 600.0),
        "apps" => ("Mac_into_pc apps", APPS.0 + 2.0 * SIDE, APPS.1 + GAP + UNDER),
        "banner" => ("Mac_into_pc notification", BANNER + 2.0 * SIDE, 130.0),
        "quicklook" => ("Quick look", 760.0, 560.0),
        l if small::is_small(l) => small::shape(l),
        l if is_finder(l) => ("Finder", FINDER.0, FINDER.1),
        l if dialogs::is_panel(l) => dialogs::SHAPE,
        _ => ("Mac_into_pc settings", SETTINGS.0, SETTINGS.1),
    };
    let finder = is_finder(label);
    let panel = dialogs::is_panel(label);
    let page = if finder { "finder" } else if small::is_small(label) { "small" } else if panel { "chooser" } else { label };
    let clear = bar || popup || panel || framed(label); // the desktop shines through
    let mut builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App(format!("{page}.html").into()))
        .title(title)
        .inner_size(w, h)
        .decorations(false)
        .skip_taskbar(!finder)
        .resizable(framed(label) && !small::is_small(label))
        .maximizable(finder)
        .minimizable(finder)
        .transparent(clear)
        .always_on_top(bar || popup)
        .shadow(framed(label))
        .focusable(!bar && label != "banner")
        .focused(false)
        .visible(false)
        .data_directory(st.dir.join("webview"))
        .additional_browser_args(BROWSER)
        .browser_accelerator_keys(false) // no F5 or Ctrl+P in a menu bar
        .general_autofill_enabled(false)
        .on_navigation(allowed)
        .on_new_window(|_, _| NewWindowResponse::Deny);
    // Windows starts a window with white behind the page, which shines through a transparent one until it is painted over.
    if clear { builder = builder.background_color(tauri::window::Color(0, 0, 0, 0)); }
    if label == "settings" { builder = builder.min_inner_size(SETTINGS_LEAST.0, SETTINGS_LEAST.1); }
    if finder { builder = builder.min_inner_size(520.0, 320.0); }
    else if !panel { builder = builder.disable_drag_drop_handler(); } // it would swallow drag and drop inside the pages; the Finder drags real files
    // Settings, Quick Look and the small ones come up with their page in them, not as an empty pane. The Finder shows itself at once, its page tells when it is slow.
    let (loaded, ready) = mpsc::channel();
    let waits = framed(label) && !finder;
    if waits { builder = builder.on_page_load(move |_, p| if p.event() == PageLoadEvent::Finished { let _ = loaded.send(()); }); }
    let window = builder.build()?;
    if let Some(h) = hwnd(&window) {
        attribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, if framed(label) { DWMWCP_ROUND } else { DWMWCP_DONOTROUND });
        if !framed(label) { attribute(h, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE); }
        if bar || label == "banner" {
            let raw = h.0 as isize;
            window.run_on_main_thread(move || unsafe {
                let h = HWND(raw as *mut _);
                if !SetWindowSubclass(h, Some(if bar { bar_proc } else { banner_proc }), 1, 0).as_bool() { state::log("a bar or the banner could not be set up"); }
                SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE)); // the procedure adds its styles
            })?;
        }
    }
    // The process behind all pages: when it ends, every page is asked, and what is dead is made anew. The page of the menu bar is always
    // there to hear it; without that every page has to listen, for any of them may go.
    browser::follow(app, &window);
    if label == "menubar" || native::has("menubar") {
        let _ = window.with_webview(|v| if let Err(e) = crate::desktop::follow_page(&v, 0, |kind, _| if kind == 1 { if let Some(app) = APP.get() { crate::revive::look_after(app); } }) { state::log(&format!("nobody hears when the pages end: {e}")) });
    }
    dress_one(app, &window);
    if waits { let _ = ready.recv_timeout(LOADS); } // a page that never comes is shown all the same: its window can be closed
    Ok(window)
}

/// How WebView2 is started. All windows have to say the same, or the later ones do not open. The first two are what wry says by itself.
/// With the last all our pages share one process: one of its own for each cost 70 MB more.
pub const BROWSER: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required --process-per-site";

/// So long a closed window stays ready for the next opening. Then it gives its memory back and is made anew when it is needed.
const KEPT: Duration = Duration::from_secs(90);
/// The menu bar opens the panel and Alt + Space the search many times a day: those two stay.
const PUT_AWAY: [&str; 5] = ["launchpad", "apps", "settings", "quicklook", "banner"];
/// When each was last asked for or seen. Read and written only under `creating`, so none goes while somebody is about to show it.
static USED: Mutex<Vec<(String, Instant)>> = Mutex::new(Vec::new());
fn used(label: &str, now: Instant) {
    let mut all = lock(&USED);
    match all.iter_mut().find(|(l, _)| l == label) { Some(u) => u.1 = now, None => all.push((label.into(), now)) }
}
fn rested(label: &str, now: Instant) -> bool { lock(&USED).iter().any(|(l, t)| l == label && now.saturating_duration_since(*t) >= KEPT) }

/// Every few seconds, from a thread of its own.
pub fn put_away(app: &AppHandle) {
    let st = app.state::<AppState>();
    for label in PUT_AWAY {
        let Some(w) = app.get_webview_window(label) else { continue };
        let shown = w.is_visible().unwrap_or(true); // asked before the lock: the answer comes from the thread of the windows
        {
            let mut busy = lock(&st.creating);
            if shown || busy.iter().any(|l| l == label) { used(label, Instant::now()); continue; }
            if !rested(label, Instant::now()) { continue; }
            busy.push(label.to_string()); // whoever wants it now waits, and makes a new one
        }
        let _ = w.destroy();
        let until = Instant::now() + Duration::from_secs(3);
        while app.get_webview_window(label).is_some() && Instant::now() < until { std::thread::sleep(Duration::from_millis(10)); }
        lock(&st.creating).retain(|l| l != label);
    }
}

/// The window, made on first use.
fn ensure(app: &AppHandle, label: &str) -> Result<WebviewWindow, String> {
    let _page = browser::making(); // before the wait for others who make it
    let st = app.state::<AppState>();
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        {
            let mut busy = lock(&st.creating);
            if !busy.iter().any(|l| l == label) {
                used(label, Instant::now());
                if let Some(w) = app.get_webview_window(label) { return Ok(w); }
                busy.push(label.to_string());
                break;
            }
        }
        if Instant::now() > until { return Err("That window did not open. Try again.".into()); }
        std::thread::sleep(Duration::from_millis(20));
    }
    let made = create(app, label);
    lock(&st.creating).retain(|l| l != label);
    made.map_err(|e| state::plain(e.to_string(), "That window did not open. Try again."))
}

/// Its page is there and hidden, for an opening that will come. From a worker thread.
pub fn ready(app: &AppHandle, label: &str) -> Result<(), String> { ensure(app, label).map(drop) }

/// The pages at the start: the bars that are not drawn here, and the two that open many times a day. When nothing else needs the browser it
/// stays off until one of these is wanted.
fn first_pages(has: impl Fn(&str) -> bool, whole: bool) -> Vec<&'static str> {
    ["menubar", "dock"].into_iter().filter(|l| !has(l)).chain(["panel", "search"].into_iter().filter(|_| !whole)).collect()
}
pub fn create_first(app: &AppHandle) -> tauri::Result<()> {
    let _ = APP.set(app.clone());
    TASKBAR_CREATED.store(unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }, Relaxed);
    for label in first_pages(native::has, native::whole()) { create(app, label)?; }
    follow_glass(app);
    put_bars(app); // without the lock: a placing that `bar_proc` began meanwhile holds it, and waits for this thread
    show_bars(app, true);
    Ok(())
}

/// Light or dark as chosen, for the pages and for what Windows adds to the framed windows.
fn dress_one(app: &AppHandle, w: &WebviewWindow) {
    let theme = lock(&app.state::<AppState>().settings).theme;
    let _ = w.set_theme(match theme { Theme::Auto => None, Theme::Light => Some(tauri::Theme::Light), Theme::Dark => Some(tauri::Theme::Dark) });
    if framed(w.label()) { trim(app, w); }
}

/// The blur behind a framed window and the line around it. With the setting "All-glass windows" Windows makes both. Otherwise neither: the
/// page is solid and draws its own corners and edge. The round corners of Windows always stay, its shadow hangs on them.
fn trimmings(clear: bool, dark: bool) -> (DWM_SYSTEMBACKDROP_TYPE, u32) {
    if !clear { return (DWMSBT_NONE, DWMWA_COLOR_NONE); }
    (DWMSBT_TRANSIENTWINDOW, if dark { 0x0052_4A4A } else { 0x00C4_BEBE }) // COLORREF: 0x00BBGGRR
}

/// Before Windows 11 22H2 there is no blur: the page has its own tint either way.
pub fn trim(app: &AppHandle, w: &WebviewWindow) {
    static ONE: Mutex<()> = Mutex::new(());
    let Some(h) = hwnd(w) else { return };
    let _one = lock(&ONE); // the settings are read under it, so the last change wins whatever the order of the threads
    let st = app.state::<AppState>();
    let (theme, clear) = { let s = lock(&st.settings); (s.theme, s.window_glass) };
    let dark = match theme { Theme::Auto => lock(&st.look).dark, Theme::Light => false, Theme::Dark => true };
    let (blur, edge) = trimmings(clear, dark);
    attribute(h, DWMWA_BORDER_COLOR, edge);
    attribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, i32::from(dark));
    attribute(h, DWMWA_SYSTEMBACKDROP_TYPE, blur);
}

/// The setting "All-glass windows" acts at once. Theme and skin come through `dress`.
fn follow_glass(app: &AppHandle) {
    let was = AtomicBool::new(lock(&app.state::<AppState>().settings).window_glass);
    let handle = app.clone();
    native::hear(app, "settings-changed", move |settings| {
        let clear = serde_json::from_str::<serde_json::Value>(settings).ok().and_then(|s| s.get("window_glass")?.as_bool());
        if clear.is_none_or(|c| was.swap(c, SeqCst) == c) { return; }
        let app = handle.clone(); // not on the thread that tells: it may hold the settings
        crate::background::aside(move || for w in app.webview_windows().values().filter(|w| framed(w.label())) { trim(&app, w); });
    });
}
pub fn dress(app: &AppHandle) { for w in app.webview_windows().values() { dress_one(app, w); } }

// ---------- where a framed window stands ----------
/// Its page draws the wallpaper behind its side, so it has to know. `first`: it is told even when it stands where it stood.
struct Move { label: String, hwnd: isize, first: bool }
/// Between two words to the same window: at most 60 a second.
const BEAT: Duration = Duration::from_millis(17);

/// Css px from the corner of its screen.
fn spot(client: Rect, screen: Rect, k: f64) -> (f64, f64) { ((client.x - screen.x) as f64 / k, (client.y - screen.y) as f64 / k) }
fn spot_of(hwnd: isize) -> Option<(f64, f64)> {
    let h = HWND(hwnd as _);
    let (screen, _, k) = screen_of(h)?;
    Some(spot(client(h).filter(|c| c.w > 0 && !unsafe { IsIconic(h) }.as_bool())?, screen, k))
}
/// The screen a window is on, what bars leave free of it, and the scale of the window.
pub fn screen_of(h: HWND) -> Option<(Rect, Rect, f64)> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let sized = |r: RECT| Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top };
    let (ok, dpi) = unsafe { (GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info).as_bool(), GetDpiForWindow(h)) };
    (ok && dpi > 0).then(|| (sized(info.rcMonitor), sized(info.rcWork), dpi as f64 / 96.0))
}

/// Asleep while nothing moves. A move during a pause is told after it, so the last place always arrives.
fn relay(moves: &mpsc::Receiver<Move>, at: impl Fn(isize) -> Option<(f64, f64)>, tell: impl Fn(&str, (f64, f64))) {
    let mut known: HashMap<String, (f64, f64)> = HashMap::new();
    while let Ok(first) = moves.recv() {
        let mut now = vec![first];
        for m in moves.try_iter().take(500) {
            match now.iter_mut().find(|o| o.label == m.label) { Some(o) => o.first |= m.first, None => now.push(m) }
        }
        for m in now {
            let Some(p) = at(m.hwnd) else { known.remove(&m.label); continue };
            if known.insert(m.label.clone(), p) != Some(p) || m.first { tell(&m.label, p); }
        }
        std::thread::sleep(BEAT);
    }
}
fn moved(app: &AppHandle, label: &str, h: HWND, first: bool) {
    static MOVES: OnceLock<mpsc::Sender<Move>> = OnceLock::new();
    let to = MOVES.get_or_init(|| {
        let ((tx, rx), app) = (mpsc::channel(), app.clone());
        crate::background::aside(move || relay(&rx, spot_of, |label, (x, y)| { let _ = app.emit_to(label, "window-place", serde_json::json!({ "x": x, "y": y })); }));
        tx
    });
    let _ = to.send(Move { label: label.into(), hwnd: h.0 as isize, first });
}

// ---------- opening and closing ----------
/// What we remember about the popups that close by themselves.
#[derive(Default)]
pub struct Popups { panel: Popup, search: Popup, launchpad: Popup, apps: Popup, banner: Popup }
#[derive(Default)]
struct Popup { view: String, x: f64, opened: Option<Instant>, lost: Option<Instant>, glass: Option<Glass>, room: f64, fading: bool, turn: u64 }
impl Popups {
    fn get(&mut self, label: &str) -> Option<&mut Popup> {
        match label { "panel" => Some(&mut self.panel), "search" => Some(&mut self.search), "launchpad" => Some(&mut self.launchpad), "apps" => Some(&mut self.apps), "banner" => Some(&mut self.banner), _ => None }
    }
    /// The view that has the button for this power action is the one that is open. What ends the session needs a second as well.
    fn may_power(&self, action: &str, now: Instant) -> bool {
        let calm = Duration::from_millis(if matches!(action, "lock" | "sleep") { 0 } else { 1000 });
        // The page changes between the three tabs by itself, so any of them may be showing Controls by now.
        let place = self.panel.view == "logo" || (action == "lock" && matches!(self.panel.view.as_str(), "control" | "today" | "weather"));
        place && !self.panel.fading && self.panel.opened.is_some_and(|t| now.duration_since(t) >= calm)
    }
}

#[derive(Debug, PartialEq)]
enum Click { Open, Close, StayClosed }

fn click(p: &Popup, visible: bool, view: &str, now: Instant) -> Click {
    if p.view != view { return Click::Open; }
    if visible { return Click::Close; }
    match p.lost { Some(t) if now.duration_since(t) < SAME_CLICK => Click::StayClosed, _ => Click::Open }
}

fn on_screen(w: &WebviewWindow) -> bool { w.is_visible().unwrap_or(false) }
/// Open, that is: not one that is just fading away.
fn visible(app: &AppHandle, w: &WebviewWindow) -> bool {
    // In this order: a fade that ends in between leaves the window off the screen.
    !lock(&app.state::<AppState>().popups).get(w.label()).is_some_and(|p| p.fading) && on_screen(w)
}

/// Before a sheet shows: look at what it is going to cover. `sheet`: its place now, `tallest`: how high it may become.
fn prepare(app: &AppHandle, w: &WebviewWindow, sheet: Rect, tallest: i32) {
    let label = w.label();
    let st = app.state::<AppState>();
    let (m, k) = *lock(&st.monitor);
    if on_screen(w) { let _ = w.hide(); backdrop::settle(); } // it would see itself
    let window = around(sheet, k);
    let more = px(LOOK, k);
    let (x, y) = ((sheet.x - more).max(m.x), (sheet.y - more).max(m.y));
    let (right, bottom) = ((sheet.x + sheet.w + more).min(m.x + m.w), (sheet.y + tallest + more).min(m.y + m.h));
    let clear = lock(&st.settings).skin != Skin::Solid; // the settings are free again while the picture is taken
    let glass = clear.then(|| backdrop::take(app, label, Rect { x, y, w: right - x, h: bottom - y }, window, k)).flatten();
    if let Some(p) = lock(&st.popups).get(label) { (p.glass, p.room) = (glass, tallest as f64 / k); }
    place(w, window);
}

/// Decide what a click on the opener of `label` means, and write it down.
fn clicked(app: &AppHandle, label: &str, w: &WebviewWindow, view: &str, x: f64) -> Click {
    let seen = visible(app, w);
    let st = app.state::<AppState>();
    let mut popups = lock(&st.popups);
    let Some(p) = popups.get(label) else { return Click::Open };
    let c = click(p, seen, view, Instant::now());
    p.lost = None;
    if c == Click::Open { *p = Popup { view: view.into(), x, opened: Some(Instant::now()), turn: p.turn + 1, ..Popup::default() }; }
    c
}

fn reveal(w: &WebviewWindow) -> Result<(), String> {
    come_up(w).map_err(|e| state::plain(e, "That window did not open. Try again."))
}

/// A window that was just made stays out of sight until its page says `window_drawn`, for a second at most: nobody sees an empty plate.
pub fn unseen_until_drawn(w: &WebviewWindow) {
    let Some(h) = hwnd(w).map(|h| h.0 as isize) else { return };
    attribute(HWND(h as _), DWMWA_CLOAK, BOOL::from(true));
    crate::background::aside(move || {
        std::thread::sleep(Duration::from_secs(1));
        attribute(HWND(h as _), DWMWA_CLOAK, BOOL::from(false));
    });
}
/// The first picture of this page stands.
#[tauri::command]
pub async fn window_drawn(app: AppHandle, window: WebviewWindow) {
    let Some(h) = hwnd(&window).filter(|_| framed(window.label())) else { return };
    attribute(h, DWMWA_CLOAK, BOOL::from(false));
    moved(&app, window.label(), h, true); // what was told before may have come before its page listened
}

/// Shows it, in front and with the keys. Never with `set_focus`: that presses Alt when Windows refuses, which opens a menu in the
/// program of the person and counts as their input.
pub fn come_up(w: &WebviewWindow) -> Result<(), String> {
    w.show().map_err(|e| e.to_string())?;
    let h = hwnd(w);
    if let Some(h) = h.filter(|_| framed(w.label())) { moved(w.app_handle(), w.label(), h, true); }
    if !h.is_some_and(|h| vt_win::focus_window(h.0 as i64)) { state::log(&format!("{} has no keyboard", w.label())); }
    Ok(())
}

pub fn open_panel(app: &AppHandle, view: &str, x: f64) -> Result<(), String> {
    if !PANELS.contains(&view) { return Err("There is no such panel.".into()); }
    let w = ensure(app, "panel")?;
    match clicked(app, "panel", &w, view, x) {
        Click::Close => hide(app, "panel"),
        Click::StayClosed => {}
        Click::Open => {
            let st = app.state::<AppState>();
            let (m, k) = *lock(&st.monitor);
            let style = lock(&st.settings).control_style;
            let sheet = |h: i32| panel_place(m, work_area(&st), k, view, x, px(panel_width(view, style), k), h);
            prepare(app, &w, sheet(if view == "notes" { m.h } else { px(420.0, k) }), sheet(m.h).h);
            reveal(&w)?; // the page asks with panel_current when it starts later than this
            let _ = app.emit("panel-view", panel_view(app));
        }
    }
    Ok(())
}

/// The panel with the button for this power action is on the screen, and long enough for it to be meant.
pub fn may_power(app: &AppHandle, action: &str) -> bool {
    lock(&app.state::<AppState>().popups).may_power(action, Instant::now()) && app.get_webview_window("panel").is_some_and(|w| on_screen(&w))
}

/// What the panel shows right now: for a page that starts after the panel was opened.
pub fn panel_view(app: &AppHandle) -> serde_json::Value { opening(app, "panel") }

/// What a popup page needs to show itself. `view` is null while it is closed.
pub fn opening(app: &AppHandle, label: &str) -> serde_json::Value {
    let open = app.get_webview_window(label).is_some_and(|w| visible(app, &w));
    let st = app.state::<AppState>();
    let mut popups = lock(&st.popups);
    match popups.get(label).filter(|_| open) {
        Some(p) => serde_json::json!({ "view": p.view, "glass": p.glass, "room": p.room }),
        None => serde_json::json!({ "view": null }),
    }
}

pub fn open_search(app: &AppHandle) -> Result<(), String> {
    let w = ensure(app, "search")?;
    match clicked(app, "search", &w, "search", 0.0) {
        Click::Close => hide(app, "search"),
        Click::StayClosed => {}
        Click::Open => {
            let st = app.state::<AppState>();
            let (m, k) = *lock(&st.monitor);
            let sheet = |h: i32| search_place(m, work_area(&st), k, px(SEARCH, k), h);
            prepare(app, &w, sheet(px(60.0, k)), sheet(px(620.0, k)).h);
            reveal(&w)?;
            let _ = app.emit("search-open", opening(app, "search"));
        }
    }
    Ok(())
}

pub fn toggle_search(app: &AppHandle) { if let Err(e) = open_search(app) { state::log(&e); } }

pub fn open_launchpad(app: &AppHandle) -> Result<(), String> {
    if lock(&app.state::<AppState>().settings).apps_style == AppsStyle::Window { return open_apps(app); }
    let w = ensure(app, "launchpad")?;
    match clicked(app, "launchpad", &w, "launchpad", 0.0) {
        Click::Close => hide(app, "launchpad"),
        Click::StayClosed => {}
        Click::Open => {
            let m = lock(&app.state::<AppState>().monitor).0;
            place(&w, m);
            reveal(&w)?;
            let _ = app.emit("launchpad-open", ());
        }
    }
    Ok(())
}

/// All apps in a window, as the Mac shows them since macOS 26.
fn open_apps(app: &AppHandle) -> Result<(), String> {
    let w = ensure(app, "apps")?;
    match clicked(app, "apps", &w, "apps", 0.0) {
        Click::Close => hide(app, "apps"),
        Click::StayClosed => {}
        Click::Open => {
            let st = app.state::<AppState>();
            let (m, k) = *lock(&st.monitor);
            let sheet = apps_place(m, work_area(&st), k);
            prepare(app, &w, sheet, sheet.h);
            reveal(&w)?;
            let _ = app.emit("apps-open", opening(app, "apps"));
        }
    }
    Ok(())
}

/// Show the banner window, never with the focus. Returns what its page needs: `{ view, glass, room }`.
pub fn open_banner(app: &AppHandle) -> Result<serde_json::Value, String> {
    let w = ensure(app, "banner")?;
    // A second message while one is shown takes its place on the same glass: hiding first would flicker.
    if visible(app, &w) { return Ok(opening(app, "banner")); }
    let st = app.state::<AppState>();
    {
        let mut popups = lock(&st.popups);
        let turn = popups.banner.turn + 1;
        popups.banner = Popup { view: "banner".into(), opened: Some(Instant::now()), turn, ..Popup::default() };
    }
    let (m, k) = *lock(&st.monitor);
    let sheet = |h: f64| banner_place(m, work_area(&st), k, px(BANNER, k), px(h, k));
    prepare(app, &w, sheet(76.0), sheet(220.0).h);
    w.show().map_err(|e| state::plain(e.to_string(), "The banner did not open."))?;
    Ok(opening(app, "banner"))
}

pub fn open_settings(app: &AppHandle) -> Result<(), String> {
    let new = app.get_webview_window("settings").is_none();
    let w = ensure(app, "settings")?;
    if new {
        let st = app.state::<AppState>();
        let k = lock(&st.monitor).1;
        place(&w, centred(work_area(&st), px(SETTINGS.0, k), px(SETTINGS.1, k)));
        unseen_until_drawn(&w);
    }
    reveal(&w)
}

/// A new Finder window, shown, each a bit lower and further right than the last.
pub fn open_finder(app: &AppHandle) -> Result<WebviewWindow, String> {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    let n = NEXT.fetch_add(1, Relaxed);
    let w = create(app, &format!("finder-{n}")).map_err(|e| state::plain(e.to_string(), "That window did not open. Try again."))?;
    let st = app.state::<AppState>();
    let k = lock(&st.monitor).1;
    let (mut to, step) = (centred(work_area(&st), px(FINDER.0, k), px(FINDER.1, k)), px(24.0, k) * ((n as i32 - 1) % 6));
    (to.x, to.y) = (to.x + step, to.y + step);
    place(&w, to);
    unseen_until_drawn(&w);
    // As other apps do it: only the first one, and its earlier place is kept for when it becomes small again.
    let alone = app.webview_windows().keys().filter(|l| is_finder(l)).count() == 1;
    if alone && crate::background::opens_large(app) { let _ = w.maximize(); }
    reveal(&w)?;
    Ok(w)
}

/// One higher for every file asked for and every closing. Reading a file can take long: a later wish wins.
static WISH: AtomicU64 = AtomicU64::new(0);
/// The number of the last closing.
static SHUT: AtomicU64 = AtomicU64::new(0);
/// Nothing was asked for since the last closing.
fn shut_last() -> bool { let n = WISH.load(SeqCst); n > 0 && n == SHUT.load(SeqCst) }

pub fn open_quicklook(app: &AppHandle, path: &Path) -> Result<(), String> {
    let mine = WISH.fetch_add(1, SeqCst) + 1;
    let still = || if WISH.load(SeqCst) == mine { Ok(()) } else { Err(String::from("Closed.")) }; // the page knows this word
    let p = vt_files::preview(path).map_err(|e| state::plain(e, "This file cannot be previewed."))?;
    still()?;
    let st = app.state::<AppState>();
    let k = lock(&st.monitor).1;
    let to = quicklook_place(work_area(&st), k, p.item.kind, p.width.zip(p.height));
    *lock(&st.current) = Some(p.clone()); // before the page exists: it asks as soon as it does
    let new = app.get_webview_window("quicklook").is_none();
    let w = ensure(app, "quicklook")?;
    if new { unseen_until_drawn(&w); }
    if let Err(e) = still() {
        if shut_last() { *lock(&st.current) = None; } // a closed file can no longer be read
        return Err(e);
    }
    place(&w, to);
    *lock(&st.current) = Some(p.clone()); // once more: a closing of a window that was not on screen yet takes the file away
    let _ = app.emit("quicklook-changed", &p);
    reveal(&w)?;
    // Closed in the very moment it was shown. A closing that comes later than this look hides the window itself.
    if shut_last() {
        let _ = w.hide();
        *lock(&st.current) = None;
        return Err("Closed.".into());
    }
    Ok(())
}

pub fn hide(app: &AppHandle, label: &str) {
    let Some(w) = app.get_webview_window(label) else { return };
    browser::touch();
    if small::is_small(label) { let _ = w.close(); return; } // made anew each time
    if matches!(label, "panel" | "search" | "apps" | "banner") {
        fade(app, &w);
        // The page fades, the menu bar puts its light out.
        let event = match label { "panel" => "panel-view", "search" => "search-open", "apps" => "apps-open", _ => "note-banner" };
        let _ = app.emit(event, serde_json::json!({ "view": null }));
        return;
    }
    if label == "quicklook" && on_screen(&w) { SHUT.store(WISH.fetch_add(1, SeqCst) + 1, SeqCst); }
    let _ = w.hide();
    if label == "launchpad" { native::corner::launchpad_gone(); }
    if label == "quicklook" {
        // However it was closed: the page stops sound and film, and the file can no longer be read.
        *lock(&app.state::<AppState>().current) = None;
        let _ = app.emit("quicklook-changed", ());
    }
}

/// The page paints itself empty first: a window keeps its last picture, and shows it again at the next opening.
fn fade(app: &AppHandle, w: &WebviewWindow) {
    // Asked before the lock is taken: the answer comes from the main thread, which may be waiting for that lock.
    let shown = on_screen(w);
    let turn = {
        let st = app.state::<AppState>();
        let mut popups = lock(&st.popups);
        let Some(p) = popups.get(w.label()) else { return };
        if p.fading || !shown { return; }
        p.fading = true;
        p.turn
    };
    let (own, goes) = (app.clone(), w.clone());
    let fades = crate::background::aside(move || {
        let (app, w) = (own, goes);
        std::thread::sleep(FADE);
        let st = app.state::<AppState>();
        {
            let mut popups = lock(&st.popups);
            let Some(p) = popups.get(w.label()) else { return };
            if p.turn != turn { return; } // opened again meanwhile
            p.fading = false;
            let _ = w.hide();
        }
        backdrop::drop_shot(&app, w.label());
    });
    if fades { return; }
    // Then without fading, or it would stand there for ever.
    if let Some(p) = lock(&app.state::<AppState>().popups).get(w.label()) { p.fading = false; }
    let _ = w.hide();
}

/// `w`, `h`: the sheet in css px, from the page itself.
pub fn resize(app: &AppHandle, label: &str, w: f64, h: f64) -> Result<(), String> {
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) { return Err("That is not a size.".into()); }
    let window = app.get_webview_window(label).ok_or("That window is not open.")?;
    let st = app.state::<AppState>();
    let (m, k) = *lock(&st.monitor);
    let (w, h) = (px(w, k).min(m.w), px(h, k).min(m.h));
    let to = match label {
        "panel" => { let (view, x) = { let p = &lock(&st.popups).panel; (p.view.clone(), p.x) }; around(panel_place(m, work_area(&st), k, &view, x, w, h), k) }
        "search" => around(search_place(m, work_area(&st), k, w, h), k),
        "apps" => around(apps_place(m, work_area(&st), k), k),
        "banner" => around(banner_place(m, work_area(&st), k, w, h), k),
        _ => return Err("This window does not change its size.".into()),
    };
    place(&window, to);
    Ok(())
}

// ---------- losing the focus ----------
fn closes_itself(label: &str) -> bool { matches!(label, "panel" | "search" | "launchpad" | "apps") }

fn is_front(w: &WebviewWindow) -> bool { hwnd(w).is_some_and(|h| h == unsafe { GetForegroundWindow() }) }

fn lost(app: &AppHandle, label: &str) {
    if let Some(p) = lock(&app.state::<AppState>().popups).get(label) { p.lost = Some(Instant::now()); }
    hide(app, label);
}

pub fn on_event(window: &Window, event: &WindowEvent) {
    let (app, label) = (window.app_handle(), window.label());
    if matches!(event, WindowEvent::Moved(_) | WindowEvent::Resized(_) | WindowEvent::Focused(true)) { browser::touch(); } // it shows, or is about to
    if let (WindowEvent::Moved(_), true) = (event, framed(label) || dialogs::is_panel(label)) {
        if let Ok(h) = window.hwnd() { moved(app, label, h, false); }
        return;
    }
    if dialogs::is_panel(label) {
        match event {
            WindowEvent::DragDrop(e) => crate::finder::dropped(app, label, e, None),
            WindowEvent::CloseRequested { api, .. } => { api.prevent_close(); dialogs::close_asked(label); } // the program first, it takes its window away
            WindowEvent::Focused(true) => dialogs::focused(label), // a question of Windows may be open: that has the word
            WindowEvent::Destroyed => dialogs::closed(label),
            _ => {}
        }
        return;
    }
    if small::is_small(label) {
        if let WindowEvent::Destroyed = event { small::closed(label); }
        return; // it closes like any window
    }
    if is_finder(label) {
        match event {
            WindowEvent::DragDrop(e) => crate::finder::dropped(window.app_handle(), label, e, None), // by a window of our own process, see drops.rs
            WindowEvent::Destroyed => crate::finder::closed(label),
            _ => {}
        }
        return; // it closes like any window
    }
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close(); // Alt+F4 hides, too
            if label == "saver" { return crate::saver::closing(); } // with a lock it stays until the PC is locked
            if !is_bar(label) { hide(app, label); }
        }
        WindowEvent::Focused(false) if closes_itself(label) => {
            let Some(w) = app.get_webview_window(label) else { return };
            if !visible(app, &w) { return; }
            if !is_front(&w) { return lost(app, label); }
            // The page lost the focus but the window is still in front: either nothing happened, or Windows is not done yet.
            let app = app.clone();
            crate::background::aside(move || {
                std::thread::sleep(Duration::from_millis(60));
                if visible(&app, &w) && !is_front(&w) { lost(&app, w.label()); }
            });
        }
        _ => {}
    }
}

/// Another program came to the front. Catches popups whose page never had the focus and so could not lose it.
pub fn close_left_behind(app: &AppHandle) {
    for label in ["panel", "search", "launchpad", "apps"] {
        let fresh = lock(&app.state::<AppState>().popups).get(label).and_then(|p| p.opened).is_none_or(|t| t.elapsed() < Duration::from_millis(400));
        if fresh { continue; }
        if app.get_webview_window(label).is_some_and(|w| visible(app, &w) && !is_front(&w)) { lost(app, label); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const M: Rect = Rect { x: 0, y: 0, w: 1920, h: 1080 };

    /// WebView2 refuses a window that wants the same folder with other options.
    #[test]
    fn every_window_starts_webview2_in_the_same_way() {
        let mut windows = 0;
        for f in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "rs")) {
            let text = std::fs::read_to_string(f.path()).unwrap();
            let made = text.matches(concat!("WebviewWindowBuilder", "::new(")).count();
            assert_eq!(made, text.matches(concat!(".additional_browser_args(", "windows_ui::BROWSER)")).count() + text.matches(concat!(".additional_browser_args(", "BROWSER)")).count(), "{:?}", f.path());
            windows += made;
        }
        assert!(windows >= 9, "{windows}");
    }

    /// A part has no page any more when it is drawn here, so its window comes from `part`.
    #[test]
    fn everybody_asks_part_for_the_window_of_a_part() {
        fn walk(dir: &Path, all: &mut Vec<(String, String)>) {
            for f in std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()) {
                if f.is_dir() { walk(&f, all); }
                else if f.extension().is_some_and(|e| e == "rs") { all.push((f.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&f).unwrap())); }
            }
        }
        let mut files = Vec::new();
        walk(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")), &mut files);
        // Each is named with the lines that are still to be changed there. What does not stand here has none.
        const LEFT: [(&str, usize); 0] = [];
        for (name, text) in files.iter().filter(|f| f.0 != "windows_ui.rs") {
            let asks = text.lines().filter(|l| l.contains("get_webview_window(") && ["menubar", "dock", "desktop", "wallpaper"].iter().any(|p| l.contains(&format!("\"{p}\"")))).count();
            let most = LEFT.iter().find(|l| l.0 == name).map_or(0, |l| l.1);
            assert!(asks <= most, "{name}: {asks} lines ask for the page of a part, use windows_ui::part");
        }
    }

    #[test]
    fn without_the_pages_of_the_parts_nothing_starts_the_browser() {
        assert_eq!(first_pages(|_| false, false), ["menubar", "dock", "panel", "search"], "as before");
        assert_eq!(first_pages(|l| l == "dock", false), ["menubar", "panel", "search"]);
        assert_eq!(first_pages(|l| l != "desktop", false), ["panel", "search"], "the page of the desktop runs the browser anyway");
        assert!(first_pages(|_| true, true).is_empty());
    }

    #[test]
    fn a_page_that_is_refused_once_still_comes() {
        let refused = || tauri::Error::WindowNotFound;
        let run = |works_at: u32, there: bool| { let mut n = 0; let r = in_three_tries(|| { n += 1; if n == works_at { Ok(n) } else { Err(refused()) } }, || there); (r.ok(), n) };
        assert_eq!(run(1, false), (Some(1), 1));
        assert_eq!(run(2, false), (Some(2), 2));
        assert_eq!(run(9, false), (None, 3));
        assert_eq!(run(9, true), (None, 1), "its name is taken: once more would only say that");
    }

    #[test]
    fn a_closed_window_rests_before_it_goes() {
        let t = Instant::now();
        assert!(!rested("test-window", t + 9 * KEPT), "nobody has seen it yet");
        used("test-window", t);
        assert!(!rested("test-window", t + KEPT / 2) && rested("test-window", t + KEPT));
        used("test-window", t + KEPT);
        assert!(!rested("test-window", t + KEPT + KEPT / 2), "opened again");
        assert!(PUT_AWAY.iter().all(|l| !is_bar(l)));
    }

    #[test]
    fn the_bars_span_the_screen() {
        assert_eq!(menubar_place(M, 1.5, 0), Rect { x: 0, y: 0, w: 1920, h: 51 });
        assert_eq!(menubar_place(M, 1.5, 72), Rect { x: 0, y: 72, w: 1920, h: 51 });
        assert_eq!(dock_place(M, 1.0, 1080), Rect { x: 0, y: 320, w: 1920, h: 760 });
        assert_eq!(dock_place(M, 1.25, 1020), Rect { x: 0, y: 70, w: 1920, h: 950 });
        assert_eq!(dock_place(M, 1.5, 1080), Rect { x: 0, y: 51, w: 1920, h: 1029 }, "never over the menu bar");
        assert_eq!(dock_place(M, 1.5, 1008), Rect { x: 0, y: 51, w: 1920, h: 957 }, "it still ends on the taskbar");
        assert_eq!(dock_place(Rect { y: -900, h: 900, ..M }, 1.0, 0), Rect { x: 0, y: -760, w: 1920, h: 760 });
    }

    #[test]
    fn the_place_kept_for_the_dock_grows_with_its_icons() {
        assert_eq!(shelf(54), 80.0);
        assert!((shelf(72) - 104.67).abs() < 0.01 && (shelf(36) - 55.33).abs() < 0.01);
        assert_eq!((px(shelf(54), 1.5), px(shelf(72), 1.25)), (120, 131));
    }

    #[test]
    fn the_dock_stands_on_a_visible_taskbar_and_otherwise_on_the_bottom() {
        let bar = Rect { x: 0, y: 1008, w: 1920, h: 72 };
        assert_eq!(bar_edges(M, Some(bar), false), (0, 1008), "visible taskbar");
        assert_eq!(bar_edges(M, None, false), (0, 1080), "hidden by us");
        assert_eq!(bar_edges(M, Some(Rect { y: 1078, ..bar }), true), (0, 1080), "auto-hide");
        assert_eq!(bar_edges(M, Some(Rect { x: 0, y: 0, w: 72, h: 1080 }), false), (0, 1080), "taskbar on the left");
        assert_eq!(bar_edges(M, Some(Rect { y: 0, ..bar }), false), (72, 1080), "taskbar at the top: the menu bar hangs under it");
        assert_eq!(bar_edges(M, Some(Rect { y: 0, ..bar }), true), (0, 1080), "at the top, auto-hiding");
        let second = Rect { x: 1920, ..M };
        assert_eq!(bar_edges(second, Some(bar), false), (0, 1080), "a taskbar on another monitor");
    }

    #[test]
    fn the_dock_reserved_its_space_asked_again_same_place() {
        // Reserving changes the work area, not the taskbar: the answer does not move.
        let bar = Some(Rect { x: 0, y: 1008, w: 1920, h: 72 });
        let first = dock_place(M, 1.5, bar_edges(M, bar, false).1);
        let again = dock_place(M, 1.5, bar_edges(M, bar, false).1);
        assert_eq!(first, again);
        assert_eq!(first.y + first.h, 1008);
    }

    #[test]
    fn the_panel_hangs_under_its_button_and_stays_on_the_screen() {
        assert_eq!(panel_place(M, M, 1.5, "logo", 200.0, 510, 300), Rect { x: 300, y: 54, w: 510, h: 300 });
        assert_eq!(panel_place(M, M, 1.5, "control", 1200.0, 510, 300).x, 1920 - 510 - 21);
        assert_eq!(panel_place(M, M, 1.5, "logo", 0.0, 510, 300).x, 8);
        assert_eq!(panel_place(M, M, 1.5, "notes", 0.0, 510, 5000).h, 1080 - 21 - 69);
        let room = Rect { x: 72, y: 0, w: 1848, h: 1008 }; // a taskbar on the left and one at the bottom
        assert_eq!(panel_place(M, room, 1.5, "notes", 0.0, 510, 5000), Rect { x: 93, y: 69, w: 510, h: 1008 - 21 - 69 });
    }

    #[test]
    fn pages_go_nowhere_but_our_own() {
        let ok = |u: &str| allowed(&tauri::Url::parse(u).unwrap());
        for good in ["http://tauri.localhost/dock.html", "https://tauri.localhost/settings.html#x", "http://vt.localhost/file?v=1"] { assert!(ok(good), "{good}"); }
        for bad in ["file:///C:/Users/me/x.html", "https://example.com/", "http://vt.localhost/icon?target=a", "http://tauri.localhost.evil.com/", "javascript:alert(1)", "data:text/html,hi"] {
            assert!(!ok(bad), "{bad}");
        }
    }

    #[test]
    fn search_is_centred_and_starts_at_16_percent() {
        assert_eq!(search_place(M, M, 1.0, 520, 84), Rect { x: 700, y: 173, w: 520, h: 84 });
        // The Apps window: css px of three screens, at three scales.
        let apps = |w: i32, h: i32, k: f64| { let m = Rect { x: 0, y: 0, w, h }; let r = apps_place(m, m, k); let css = |v: i32| (v as f64 / k).round() as i32; (css(r.x), css(r.y), css(r.w), css(r.h)) };
        assert_eq!(apps(2560, 1600, 1.5), (431, 167, 844, 616));
        assert_eq!(apps(1280, 720, 1.0), (269, 113, 742, 412));
        assert_eq!(apps(5120, 2880, 2.0), (858, 226, 844, 616));
        assert_eq!(search_place(M, Rect { h: 300, ..M }, 1.0, 680, 640).h, 300 - 8 - 173, "not over the taskbar");
    }

    #[test]
    fn quick_look_takes_the_shape_of_the_picture() {
        let r = quicklook_place(M, 1.0, FileKind::Image, Some((4000, 2000)));
        assert_eq!((r.w, r.h), (1344, 668 + 42), "4 at each side and below, 38 above");
        let r = quicklook_place(M, 1.0, FileKind::Image, Some((1000, 3000)));
        assert_eq!((r.w, r.h), (420, 756), "a very tall picture still leaves room for the header buttons");
        let r = quicklook_place(M, 1.0, FileKind::Pdf, None);
        assert_eq!((r.w, r.h), (1344, 756));
        assert_eq!(quicklook_place(M, 1.0, FileKind::Text, None), Rect { x: 580, y: 260, w: 760, h: 560 });
    }

    #[test]
    fn power_needs_the_panel_that_has_the_button() {
        let t = Instant::now();
        let later = t + Duration::from_millis(1000);
        let mut p = Popups::default();
        for a in ["lock", "sleep", "restart", "shutdown", "signout"] { assert!(!p.may_power(a, later), "{a}: nothing was ever opened"); }
        p.panel.opened = Some(t);
        p.panel.view = "logo".into();
        for a in ["lock", "sleep"] { assert!(p.may_power(a, t), "{a} acts at once"); }
        for a in ["restart", "shutdown", "signout"] {
            assert!(!p.may_power(a, t + Duration::from_millis(999)) && p.may_power(a, later), "{a} waits a second");
        }
        for tab in ["control", "today", "weather"] {
            p.panel.view = tab.into();
            assert!(p.may_power("lock", t), "{tab}: Controls has a Lock button");
            for a in ["sleep", "restart", "shutdown", "signout"] { assert!(!p.may_power(a, later), "{a} is only in the menu"); }
        }
        p.panel.view = "tray".into();
        assert!(!p.may_power("lock", later), "no Lock button there");
        p.panel.view = "logo".into();
        p.panel.fading = true;
        for a in ["lock", "sleep", "restart", "shutdown", "signout"] { assert!(!p.may_power(a, later), "{a}: the menu is closing"); }
    }

    #[test]
    fn a_click_on_the_open_button_closes_and_does_not_open_again() {
        let t = Instant::now();
        let ms = Duration::from_millis;
        let mut p = Popup::default();
        assert_eq!(click(&p, false, "logo", t), Click::Open);
        p.view = "logo".into();
        assert_eq!(click(&p, true, "logo", t), Click::Close);
        assert_eq!(click(&p, true, "control", t), Click::Open, "another view");
        p.lost = Some(t);
        assert_eq!(click(&p, false, "logo", t + ms(120)), Click::StayClosed);
        assert_eq!(click(&p, false, "control", t + ms(120)), Click::Open);
        assert_eq!(click(&p, false, "logo", t + ms(260)), Click::Open);
    }

    #[test]
    fn glass_and_line_of_windows_only_with_all_glass_windows() {
        for dark in [false, true] {
            assert_eq!(trimmings(false, dark), (DWMSBT_NONE, DWMWA_COLOR_NONE), "the page draws its own edge");
            assert_eq!(trimmings(true, dark).0, DWMSBT_TRANSIENTWINDOW);
        }
        assert_ne!(trimmings(true, false).1, trimmings(true, true).1);
        for (l, is) in [("settings", true), ("quicklook", true), ("finder-3", true), ("small-1", true), ("panel", false), ("menubar", false), ("tile", false)] { assert_eq!(framed(l), is, "{l}"); }
    }

    #[test]
    fn a_window_is_told_where_it_stands_on_its_own_screen() {
        let at = |x, y| Rect { x, y, w: 900, h: 600 };
        assert_eq!(spot(at(300, 150), M, 1.5), (200.0, 100.0));
        assert_eq!(spot(at(2020, -80), Rect { x: 1920, y: -180, w: 2560, h: 1440 }, 1.0), (100.0, 100.0), "the second screen");
        assert_eq!(spot(at(-30, 60), M, 1.25), (-24.0, 48.0), "half out at the left");
    }

    #[test]
    fn a_moving_window_hears_of_it_60_times_a_second_and_always_of_the_last_place() {
        use std::sync::{atomic::AtomicI64, Arc};
        let (tx, rx) = mpsc::channel();
        let (place, said) = (Arc::new(AtomicI64::new(0)), Arc::new(Mutex::new(Vec::new())));
        let (p, s) = (place.clone(), said.clone());
        let thread = std::thread::spawn(move || relay(&rx, |h| (h != 9).then(|| (p.load(SeqCst) as f64, h as f64)), |l, at| lock(&s).push((Instant::now(), l.to_string(), at))));
        let send = |label: &str, hwnd, first| tx.send(Move { label: label.into(), hwnd, first }).unwrap();
        for n in 1..=200 {
            place.store(n, SeqCst);
            send("finder-1", 1, false);
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(BEAT * 3);
        let all = std::mem::take(&mut *lock(&said));
        assert_eq!(all.last().map(|w| w.2), Some((200.0, 1.0)));
        assert!(all.len() > 2 && all.windows(2).all(|w| w[1].0 - w[0].0 >= BEAT), "{} words", all.len());
        // The same place again is no news, but a window that was just shown is told all the same. One that is gone hears nothing.
        send("finder-1", 1, false);
        send("settings", 2, false);
        send("quicklook", 9, true);
        std::thread::sleep(BEAT * 4);
        assert_eq!(lock(&said).drain(..).map(|w| w.1).collect::<Vec<_>>(), ["settings"]);
        send("finder-1", 1, false);
        send("finder-1", 1, true);
        drop(tx);
        thread.join().unwrap(); // it ends with the last sender
        assert_eq!(lock(&said).iter().filter(|w| w.1 == "finder-1").count(), 1);
    }
}
