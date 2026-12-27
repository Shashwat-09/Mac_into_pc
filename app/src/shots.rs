//! Screenshots: Alt+Shift+3 (all), Alt+Shift+4 (an area) and Alt+Shift+5 (the bar: all, a window, an area). With 3 and 4 Ctrl as
//! well: to the clipboard only.
//!
//! Two windows of our own, made on first use: "shot" lies over the whole monitor with the frozen screen while an area is
//! chosen, "card" is the small sheet in the corner afterwards. The frozen screen and the small picture live in memory only,
//! and only as long as their window shows them.
use crate::{
    backdrop::{self, Glass},
    background::guard,
    commands::{self, run},
    mouse::CssRect,
    settings::Skin,
    state::{self, lock, AppState},
    windows_ui::{self, px},
};
use image::{codecs::png::{CompressionType, FilterType, PngEncoder}, ExtendedColorType, ImageEncoder};
use serde::Serialize;
use std::{
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::{atomic::{AtomicU64, Ordering::SeqCst}, mpsc::{channel, sync_channel, RecvTimeoutError}, Arc, Mutex, TryLockError},
    time::Duration,
};
use tauri::{webview::NewWindowResponse, AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use vt_win::{shot::{self, Pixels}, Rect};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, SYSTEMTIME, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND};
use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVE_FILE_FLAGS};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, VK_ESCAPE,
};
use windows::Win32::UI::Shell::{DefSubclassProc, FOLDERID_Pictures, FOLDERID_Screenshots, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetMessageW, GetWindowLongPtrW, PostThreadMessageW, SetWindowLongPtrW, GWL_EXSTYLE, MSG, STYLESTRUCT, SWP_NOACTIVATE,
    WINDOWPOS, WM_HOTKEY, WM_QUIT, WM_STYLECHANGING, WM_WINDOWPOSCHANGING, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

const OVERLAY: &str = "shot";
const CARD: &str = "card";

/// Css px of the corner preview. Same values as in ui/card.css.
const CARD_W: f64 = 232.0;
const PICTURE_W: f64 = 224.0;
/// Around the picture: a frame of 4.
const CARD_MORE: f64 = 8.0;
/// Without a picture: a line or two that say what went wrong.
const CARD_WORDS: f64 = 60.0;
/// Room for the shadow inside the window.
const SIDE: f64 = 30.0;
const ABOVE: f64 = 16.0;
const UNDER: f64 = 44.0;
/// Between the sheet and the edge of the work area.
const EDGE: f64 = 24.0;
/// How far around the sheet its glass looks.
const LOOK: f64 = 48.0;

/// The panel fades for 130 ms before its window goes.
const POPUP_GONE: Duration = Duration::from_millis(180);
const CARD_FADE: Duration = Duration::from_millis(130);
/// The page needs a moment to paint itself empty: a window keeps its last picture and would show it at the next opening.
const EMPTIED: Duration = Duration::from_millis(60);
const CARD_STAYS: Duration = Duration::from_secs(6);
/// After the mouse has left the card.
const CARD_LINGERS: Duration = Duration::from_secs(2);
const STEP: Duration = Duration::from_millis(200);
/// The longest time that the bar can ask to wait before a picture is taken.
const LONGEST_WAIT: Duration = Duration::from_secs(10);
const NO_SCREEN: &str = "Windows did not let Mac_into_pc copy the screen.";
/// So long the page may take to show the picture, and an answer to close the overlay. It must never lie over the screen for ever.
const PATIENCE: Duration = Duration::from_secs(3);

static NEXT: AtomicU64 = AtomicU64::new(1);
static FROZEN: Mutex<Option<Frozen>> = Mutex::new(None);
static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);
/// One change of the card at a time, so that the end of an old one never takes a new one with it.
static CARD_TURN: Mutex<()> = Mutex::new(());
static MAKING: Mutex<()> = Mutex::new(());
/// Held while the overlay opens and while it goes. `FROZEN` may be emptied without it: then whoever opens hides it again.
static OVERLAY_TURN: Mutex<()> = Mutex::new(());
/// Esc is ours as long as the overlay is on the screen, whatever its page does.
static ESC: Mutex<Option<Keys>> = Mutex::new(None);

/// `shown`: the page has said that the picture can be seen. `front`: None until the window is on the screen.
struct Frozen { overlay: Overlay, scale: f64, pixels: Pixels, png: Arc<Vec<u8>>, shown: bool, front: Option<Front> }
struct Shown { card: Card, png: Arc<Vec<u8>>, sheet: Rect }

/// PNG. `which`: "screen" = the frozen screen under the area overlay, "card" = small picture of the last screenshot.
pub fn picture(_app: &AppHandle, which: &str) -> Option<Vec<u8>> {
    let png = match which {
        "screen" => lock(&FROZEN).as_ref()?.png.clone(),
        "card" => lock(&SHOWN).as_ref().filter(|s| !s.png.is_empty())?.png.clone(),
        _ => return None,
    };
    Some(png.to_vec())
}

// ---------- commands ----------
/// `mode`: "screen", "area" or "bar". For the menu; the shortcuts do the same.
#[tauri::command]
pub async fn shot_begin(app: AppHandle, mode: String, copy: bool) -> Result<(), String> { run(move || begin(&app, &mode, copy)).await }

/// `bar`: with the bar at the bottom, and then `windows`: those that can be chosen, front to back.
#[derive(Debug, Clone, Serialize)]
pub struct Overlay { pub v: u64, pub copy: bool, pub w: f64, pub h: f64, pub bar: bool, pub windows: Vec<Shape> }
/// Where a window is in the frozen picture, in css px of the overlay.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Shape { pub title: String, pub x: f64, pub y: f64, pub w: f64, pub h: f64 }
/// For the overlay page: which picture to show. None while there is none.
#[tauri::command]
pub async fn shot_current(_app: AppHandle) -> Result<Option<Overlay>, String> { run(|| Ok(lock(&FROZEN).as_ref().map(|f| f.overlay.clone()))).await }

/// The overlay page says that the picture can be seen. Without this the overlay closes again.
#[tauri::command]
pub async fn shot_shown() -> Result<(), String> {
    if let Some(f) = lock(&FROZEN).as_mut() { f.shown = true; }
    Ok(())
}

/// The area in css px of the overlay, or null: given up. `wait`: seconds until the picture is taken, of the screen as it is then.
#[tauri::command]
pub async fn shot_take(app: AppHandle, area: Option<CssRect>, copy: bool, wait: Option<u32>) -> Result<(), String> {
    if let Some((v, _)) = open_now() { watchdog(&app, v, true); }
    run(move || {
        let Some(frozen) = close_overlay(&app) else { return Ok(()) };
        let Some(area) = area else { return Ok(()) };
        let cut = |p: &Pixels, k: f64| real(area, k, p.w, p.h).and_then(|r| p.crop(r)).ok_or_else(|| "That area is empty.".to_string());
        let wait = Duration::from_secs(wait.unwrap_or(0).into()).min(LONGEST_WAIT);
        if wait.is_zero() {
            let part = cut(&frozen.pixels, frozen.scale);
            drop(frozen);
            return finish(&app, part, copy);
        }
        drop(frozen);
        std::thread::sleep(wait);
        if open_now().is_some() { return Ok(()); } // the next one was begun meanwhile
        clear_view(&app);
        let (m, k) = *lock(&app.state::<AppState>().monitor);
        finish(&app, shot::screen(m).ok_or_else(|| NO_SCREEN.to_string()).and_then(|p| cut(&p, k)), copy)
    })
    .await
}

/// `path` is null when the picture is in the clipboard only, and when there is a `problem`: a sentence in place of the picture.
#[derive(Debug, Clone, Serialize)]
pub struct Card { pub v: u64, pub path: Option<String>, pub w: u32, pub h: u32, pub problem: Option<String>, pub glass: Option<Glass> }
#[tauri::command]
pub async fn shot_card(_app: AppHandle) -> Result<Option<Card>, String> { run(|| Ok(lock(&SHOWN).as_ref().map(|s| s.card.clone()))).await }

/// `what`: open, reveal, copy or close.
#[tauri::command]
pub async fn shot_action(app: AppHandle, what: String) -> Result<(), String> {
    let shown = lock(&SHOWN).as_ref().map(|s| (s.card.v, s.card.path.clone()));
    let Some((v, path)) = shown else { return Ok(()) };
    if what != "close" {
        let path = path.ok_or("This picture is only in the clipboard.")?;
        let app = app.clone();
        match what.as_str() {
            "reveal" => commands::reveal(path).await?,
            "open" => run(move || windows_ui::open_quicklook(&app, Path::new(&path))).await?,
            "copy" => return run(move || copy_file(&app, Path::new(&path))).await, // the card stays and says so
            _ => return Err("There is no such button.".into()),
        }
    }
    run(move || {
        close_card(&app, v);
        Ok(())
    })
    .await
}

// ---------- taking ----------
fn begin(app: &AppHandle, mode: &str, copy: bool) -> Result<(), String> {
    if !matches!(mode, "screen" | "area" | "bar") { return Err("There is no such screenshot.".into()); }
    static BUSY: Mutex<()> = Mutex::new(());
    let _one = match BUSY.try_lock() {
        Ok(g) => g,
        Err(TryLockError::Poisoned(e)) => e.into_inner(),
        Err(TryLockError::WouldBlock) => return Ok(()), // the key was pressed twice
    };
    if open_now().is_some() {
        if on_screen(app, OVERLAY) { return Ok(()); }
        close_overlay(app); // its window was hidden by someone else
    }
    clear_view(app);
    let (m, k) = *lock(&app.state::<AppState>().monitor);
    let bar = mode == "bar";
    let windows = if bar { shapes(m, k) } else { Vec::new() };
    let pixels = shot::screen(m).ok_or(NO_SCREEN)?;
    if mode == "screen" { return finish(app, Ok(pixels), copy); }

    let v = NEXT.fetch_add(1, SeqCst);
    let overlay = Overlay { v, copy, w: m.w as f64 / k, h: m.h as f64 / k, bar, windows };
    let png = Arc::new(png(&pixels)?);
    let _turn = lock(&OVERLAY_TURN);
    *lock(&FROZEN) = Some(Frozen { overlay: overlay.clone(), scale: k, pixels, png, shown: false, front: None }); // before the page exists: it asks as soon as it does
    // A crash in here must not leave the window on the screen or Esc in our hands either.
    let opened = guard(|| {
        let w = window(app, OVERLAY)?;
        windows_ui::place(&w, m);
        let old = lock(&ESC).take(); // of an overlay that is still closing: Esc must be free before it can be ours again
        drop(old);
        let esc = hold_esc(app);
        *lock(&ESC) = esc;
        if let Some(f) = lock(&FROZEN).as_mut() { f.front = Some(Front { before: in_front(), held: false }); }
        windows_ui::come_up(&w).map_err(|e| state::plain(e, "The screenshot did not start. Try again."))
    });
    let opened = opened.unwrap_or_else(|| Err("The screenshot did not start. Try again.".into()));
    if opened.is_err() {
        lock(&FROZEN).take();
        let _ = app.emit("shot-open", ()); // the page may have asked already
    }
    if open_now().is_none() { // or it was closed while it opened
        put_overlay_away(app);
        return opened;
    }
    let _ = app.emit("shot-open", &overlay);
    watchdog(app, v, false);
    Ok(())
}

/// The windows that can be seen on monitor `m`, front to back.
fn shapes(m: Rect, k: f64) -> Vec<Shape> {
    let seen = vt_win::list_windows().into_iter().filter(|w| !w.minimized);
    seen.filter_map(|w| shape(w.title, vt_win::thumbs::frame(w.hwnd)?, m, k)).collect()
}
/// The part of a window that is on monitor `m`. None: nothing of it.
fn shape(title: String, r: Rect, m: Rect, k: f64) -> Option<Shape> {
    let (x, y) = (r.x.max(m.x), r.y.max(m.y));
    let (w, h) = ((r.x + r.w).min(m.x + m.w) - x, (r.y + r.h).min(m.y + m.h) - y);
    let css = |v: i32| v as f64 / k;
    (w > 0 && h > 0).then(|| Shape { title, x: css(x - m.x), y: css(y - m.y), w: css(w), h: css(h) })
}

/// The overlay that is open, and whether its page has shown the picture.
fn open_now() -> Option<(u64, bool)> { lock(&FROZEN).as_ref().map(|f| (f.overlay.v, f.shown)) }

/// Looks once, a while later, whether overlay `v` is stuck. `taken`: its page has asked to end it.
fn watchdog(app: &AppHandle, v: u64, taken: bool) {
    let app = app.clone();
    crate::background::aside(move || {
        std::thread::sleep(PATIENCE);
        if stuck(open_now(), v, taken, || on_screen(&app, OVERLAY)) {
            state::log(if taken { "the overlay did not close, so it is closed now" } else { "the overlay showed no picture, so it is closed" });
            close_overlay(&app);
        }
    });
}

/// `visible`: is the window on the screen? Only asked when no overlay should be.
fn stuck(now: Option<(u64, bool)>, v: u64, taken: bool, visible: impl FnOnce() -> bool) -> bool {
    match now {
        Some((n, shown)) => n == v && (taken || !shown),
        None => visible(),
    }
}

/// Who has the focus while the overlay is open. `before`: the window in front when it opened; it stays there when Windows does
/// not give us the focus. `held`: the overlay had the focus.
struct Front { before: isize, held: bool }
impl Front {
    /// `now`: the window in front, 0 for none, as between two windows.
    fn left_behind(&self, now: isize, ours: isize) -> bool { now != 0 && now != ours && (self.held || now != self.before) }
}

fn in_front() -> isize { unsafe { GetForegroundWindow() }.0 as isize }
fn left_behind(app: &AppHandle, v: u64) -> bool {
    let ours = app.get_webview_window(OVERLAY).as_ref().and_then(windows_ui::hwnd).map_or(0, |h| h.0 as isize);
    lock(&FROZEN).as_ref().filter(|f| f.overlay.v == v).and_then(|f| f.front.as_ref()).is_some_and(|f| f.left_behind(in_front(), ours))
}

/// Another program came to the front. An overlay that never had the focus is not told that it lost it.
pub fn close_left_behind(app: &AppHandle) {
    let Some((v, _)) = open_now() else { return };
    if !left_behind(app, v) { return; }
    let app = app.clone();
    crate::background::aside(move || {
        // Windows puts a window of its own in front for a moment while the focus passes.
        std::thread::sleep(EMPTIED);
        if left_behind(&app, v) { give_up(&app); }
    });
}

fn on_screen(app: &AppHandle, label: &str) -> bool { app.get_webview_window(label).is_some_and(|w| w.is_visible().unwrap_or(false)) }

/// Our own popups and the last card do not belong in the picture.
fn clear_view(app: &AppHandle) {
    crate::desktop::put_down();
    let popup = on_screen(app, "panel") || on_screen(app, "search");
    for label in ["panel", "search"] { windows_ui::hide(app, label); }
    {
        let _turn = lock(&CARD_TURN);
        put_card_away(app, EMPTIED);
    }
    if popup { std::thread::sleep(POPUP_GONE); }
    backdrop::settle();
}

/// The frozen screen, which is gone from memory once the caller drops it. None: the overlay was closed already; a window that is
/// still there goes all the same.
fn close_overlay(app: &AppHandle) -> Option<Frozen> {
    let frozen = lock(&FROZEN).take(); // at once: an overlay that is just opening sees it and goes
    let _turn = lock(&OVERLAY_TURN);
    if open_now().is_none() {
        if frozen.is_some() { let _ = app.emit("shot-open", ()); }
        put_overlay_away(app);
    }
    frozen
}

/// Hold `OVERLAY_TURN`.
fn put_overlay_away(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(OVERLAY) { let _ = w.hide(); }
    let esc = lock(&ESC).take();
    drop(esc); // waits until the key is free
}

/// Not asked for by the page, which gets a moment to empty itself. Then the overlay closes, whatever the page did.
fn give_up(app: &AppHandle) {
    if open_now().is_some() {
        let _ = app.emit("shot-open", ());
        std::thread::sleep(EMPTIED);
    }
    close_overlay(app);
}

/// Css px of the overlay to pixels of the picture. Both edges are rounded, not the size, as ui/shot.js does.
fn real(a: CssRect, k: f64, w: u32, h: u32) -> Option<Rect> {
    if ![a.x, a.y, a.w, a.h, k].iter().all(|n| n.is_finite()) { return None; }
    let edge = |css: f64, end: u32| (css * k).round().clamp(0.0, end as f64) as i32;
    let (x, y, right, bottom) = (edge(a.x, w), edge(a.y, h), edge(a.x + a.w, w), edge(a.y + a.h, h));
    (right > x && bottom > y).then_some(Rect { x, y, w: right - x, h: bottom - y })
}

/// Save or copy, then show the card: it says how it went, also when it did not.
fn finish(app: &AppHandle, picture: Result<Pixels, String>, copy: bool) -> Result<(), String> {
    let done = picture.and_then(|p| {
        let file = png(&p)?;
        let path = if copy {
            to_clipboard(app, &file, &dib(&p))?;
            None
        } else {
            Some(save(&folder()?, &unsafe { GetLocalTime() }, &file)?.to_string_lossy().into_owned())
        };
        let twice = 2 * PICTURE_W as u32; // sharp on any screen
        Ok((png(&p.fit(twice, twice))?, (p.w, p.h), path))
    });
    match done {
        Ok((small, size, path)) => show_card(app, small, size, path, None),
        Err(e) => {
            state::log(&e);
            show_card(app, Vec::new(), (0, 0), None, Some(e))
        }
    }
}

fn png(p: &Pixels) -> Result<Vec<u8>, String> {
    // The screen is never see-through, and a file without that channel is smaller.
    let rgb: Vec<u8> = p.rgba.as_chunks::<4>().0.iter().flat_map(|c| [c[0], c[1], c[2]]).collect();
    let mut file = Vec::new();
    PngEncoder::new_with_quality(&mut file, CompressionType::Fast, FilterType::Adaptive)
        .write_image(&rgb, p.w, p.h, ExtendedColorType::Rgb8)
        .map_err(|e| state::plain(e.to_string(), "The picture could not be made."))?;
    Ok(file)
}

// ---------- the file ----------
/// The Screenshots folder of this user, wherever it was moved to. Windows only has it after its own first screenshot.
fn folder() -> Result<PathBuf, String> {
    crate::dock::known_folder(&FOLDERID_Screenshots)
        .or_else(|| crate::dock::known_folder(&FOLDERID_Pictures).map(|p| p.join("Screenshots")))
        .ok_or_else(|| "Windows did not say where your Pictures folder is.".into())
}

/// `n`: 1 for the first of this second.
fn name(t: &SYSTEMTIME, n: u32) -> String {
    let again = if n > 1 { format!(" {n}") } else { String::new() };
    format!("Screenshot {:04}-{:02}-{:02} at {:02}.{:02}.{:02}{again}.png", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// Written under another name first, so that nobody ever sees half a picture. Never replaces a file.
fn save(dir: &Path, time: &SYSTEMTIME, png: &[u8]) -> Result<PathBuf, String> {
    let failed = |e: String| state::plain(e, "The screenshot could not be saved.");
    std::fs::create_dir_all(dir).map_err(|e| failed(e.to_string()))?;
    let part = dir.join(format!(".mac_into_pc-{}-{}.part", std::process::id(), NEXT.fetch_add(1, SeqCst)));
    let wide = |p: &Path| p.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<u16>>();
    let from = wide(&part);
    let saved = std::fs::write(&part, png).map_err(|e| e.to_string()).and_then(|_| {
        for n in 1..1000 {
            let to = dir.join(name(time, n));
            // std::fs::rename would replace a file that is there; this fails instead.
            match unsafe { MoveFileExW(PCWSTR(from.as_ptr()), PCWSTR(wide(&to).as_ptr()), MOVE_FILE_FLAGS(0)) } {
                Ok(()) => return Ok(to),
                Err(_) if to.exists() => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        Err("every name is taken".into())
    });
    saved.map_err(|e| {
        let _ = std::fs::remove_file(&part);
        failed(e)
    })
}

// ---------- the clipboard ----------
/// What Windows calls a DIB: a BMP file without its first header. Windows makes the other bitmap formats from it by itself.
fn dib(p: &Pixels) -> Vec<u8> {
    let stride = (p.w as usize * 3).next_multiple_of(4);
    let size = stride * p.h as usize;
    let mut d = Vec::with_capacity(40 + size);
    for n in [40, p.w, p.h, 1 | 24 << 16, 0, size as u32, 2835, 2835, 0, 0] { d.extend_from_slice(&n.to_le_bytes()); }
    for line in p.rgba.chunks_exact(p.w as usize * 4).rev() {
        d.extend(line.as_chunks::<4>().0.iter().flat_map(|c| [c[2], c[1], c[0]]));
        d.resize(d.len().next_multiple_of(4), 0); // 40 and whole lines are multiples of four, so this pads the line
    }
    d
}

/// Memory that belongs to us until the clipboard takes it.
struct Block(HGLOBAL);
impl Block {
    fn new(data: &[u8]) -> Option<Block> {
        unsafe {
            let b = Block(GlobalAlloc(GMEM_MOVEABLE, data.len()).ok()?);
            let to = GlobalLock(b.0);
            if to.is_null() { return None; }
            std::ptr::copy_nonoverlapping(data.as_ptr(), to.cast(), data.len());
            let _ = GlobalUnlock(b.0);
            Some(b)
        }
    }
    fn hand_over(self, format: u32) -> bool {
        let taken = unsafe { SetClipboardData(format, Some(HANDLE(self.0 .0))) }.is_ok();
        if taken { std::mem::forget(self); }
        taken
    }
}
impl Drop for Block {
    fn drop(&mut self) { let _ = unsafe { GlobalFree(Some(self.0)) }; }
}

/// Only ever because the user asked for it. As PNG for the programs that know it, as a bitmap for all others.
fn to_clipboard(app: &AppHandle, png: &[u8], dib: &[u8]) -> Result<(), String> {
    const CF_DIB: u32 = 8;
    let (picture, bitmap) = Block::new(png).zip(Block::new(dib)).ok_or("There is not enough memory for this picture.")?;
    let owner = windows_ui::part(app, "menubar");
    let mut tries = 0;
    while let Err(e) = unsafe { OpenClipboard(owner) } {
        tries += 1;
        if tries == 10 { return Err(state::plain(e.to_string(), "The clipboard is in use by another program. Try again.")); }
        std::thread::sleep(Duration::from_millis(30));
    }
    let done = unsafe {
        let format = RegisterClipboardFormatW(w!("PNG"));
        let empty = EmptyClipboard().is_ok();
        let png = empty && format != 0 && picture.hand_over(format);
        let bitmap = empty && bitmap.hand_over(CF_DIB);
        let _ = CloseClipboard();
        png || bitmap
    };
    if done { Ok(()) } else { Err("The picture could not be copied. Try again.".into()) }
}

fn copy_file(app: &AppHandle, path: &Path) -> Result<(), String> {
    let file = std::fs::read(path).map_err(|e| state::plain(e.to_string(), "That file is no longer there."))?;
    let img = image::load_from_memory(&file).map_err(|e| state::plain(e.to_string(), "That picture could not be read."))?.into_rgba8();
    to_clipboard(app, &file, &dib(&Pixels { w: img.width(), h: img.height(), rgba: img.into_raw() }))
}

// ---------- the card in the corner ----------
/// Height of the sheet in css px for a picture of this size. Same sum as in ui/card.css.
fn card_height((w, h): (u32, u32)) -> f64 {
    if w == 0 || h == 0 { CARD_WORDS } else { (PICTURE_W * h as f64 / w as f64).clamp(56.0, 168.0) + CARD_MORE }
}

/// At the lower right of the work area, and above the dock when that reaches so far. `dock`: what the dock covers.
fn card_place(work: Rect, k: f64, height: f64, dock: &[Rect]) -> Rect {
    let (w, h, edge) = (px(CARD_W, k), px(height, k), px(EDGE, k));
    let x = work.x + work.w - edge - w;
    let near = dock.iter().filter(|d| d.x < x + w + edge && d.x + d.w > x - edge);
    let bottom = near.map(|d| d.y).fold(work.y + work.h, i32::min) - edge;
    Rect { x, y: (bottom - h).max(work.y), w, h }
}

fn dock_covers(st: &AppState, k: f64) -> Vec<Rect> {
    let mouse = lock(&st.mouse);
    let dock = &mouse.bars[1];
    let hot = dock.hot.iter().flatten().filter(|_| mouse.dock_shown);
    hot.map(|r| Rect { x: dock.place.x + px(r.x, k), y: dock.place.y + px(r.y, k), w: px(r.w, k), h: px(r.h, k) }).collect()
}

fn show_card(app: &AppHandle, png: Vec<u8>, size: (u32, u32), path: Option<String>, problem: Option<String>) -> Result<(), String> {
    let _turn = lock(&CARD_TURN);
    let w = window(app, CARD)?;
    put_card_away(app, EMPTIED);
    backdrop::settle(); // the overlay is gone too: the glass shows what is really there
    let st = app.state::<AppState>();
    let (m, k) = *lock(&st.monitor);
    let sheet = card_place(windows_ui::work_area(&st), k, card_height(size), &dock_covers(&st, k));
    let (side, above) = (px(SIDE, k), px(ABOVE, k));
    let place = Rect { x: sheet.x - side, y: sheet.y - above, w: sheet.w + 2 * side, h: sheet.h + above + px(UNDER, k) };
    let more = px(LOOK, k);
    let (x, y) = ((sheet.x - more).max(m.x), (sheet.y - more).max(m.y));
    let look = Rect { x, y, w: (sheet.x + sheet.w + more).min(m.x + m.w) - x, h: (sheet.y + sheet.h + more).min(m.y + m.h) - y };
    let solid = lock(&st.settings).skin == Skin::Solid;
    let glass = if solid { None } else { backdrop::take(app, CARD, look, place, k) };
    let v = NEXT.fetch_add(1, SeqCst);
    let card = Card { v, path, w: size.0, h: size.1, problem, glass };
    *lock(&SHOWN) = Some(Shown { card: card.clone(), png: Arc::new(png), sheet });
    windows_ui::place(&w, place);
    // Without the focus, see `card_proc`.
    if let Err(e) = w.show() {
        put_card_away(app, EMPTIED);
        return Err(state::plain(e.to_string(), "The preview did not open."));
    }
    let _ = app.emit("shot-card", &card);
    let app = app.clone();
    crate::background::aside(move || {
        let mut left = CARD_STAYS;
        while !left.is_zero() {
            std::thread::sleep(STEP);
            let sheet = lock(&SHOWN).as_ref().filter(|s| s.card.v == v).map(|s| s.sheet);
            let Some(sheet) = sheet else { return };
            let (x, y) = vt_win::cursor();
            left = stays(left, x >= sheet.x && x < sheet.x + sheet.w && y >= sheet.y && y < sheet.y + sheet.h);
        }
        close_card(&app, v);
    });
    Ok(())
}

/// One step of the clock, which stands still while the mouse is over the card.
fn stays(left: Duration, over: bool) -> Duration { if over { left.max(CARD_LINGERS) } else { left.saturating_sub(STEP) } }

/// Nothing happens when another card has taken the place of this one.
fn close_card(app: &AppHandle, v: u64) {
    let _turn = lock(&CARD_TURN);
    let still = lock(&SHOWN).as_ref().is_some_and(|s| s.card.v == v);
    if still { put_card_away(app, CARD_FADE); }
}

/// The page fades or empties itself in the time of `wait`, then the window and both pictures go. Hold `CARD_TURN`.
fn put_card_away(app: &AppHandle, wait: Duration) {
    if on_screen(app, CARD) {
        let _ = app.emit("shot-card", ());
        std::thread::sleep(wait);
        if let Some(w) = app.get_webview_window(CARD) { let _ = w.hide(); }
    }
    lock(&SHOWN).take();
    backdrop::drop_shot(app, CARD);
}

// ---------- the two windows ----------
/// Made on first use, hidden afterwards. From a worker thread only.
fn window(app: &AppHandle, label: &str) -> Result<WebviewWindow, String> {
    let _page = crate::native::browser::making();
    let _one = lock(&MAKING);
    if let Some(w) = app.get_webview_window(label) { return Ok(w); }
    create(app, label).map_err(|e| state::plain(e.to_string(), "That window did not open. Try again."))
}

fn create(app: &AppHandle, label: &str) -> tauri::Result<WebviewWindow> {
    let card = label == CARD;
    // Both are see-through: around the card is only its shadow, and the overlay shows the live screen until the frozen one is
    // painted, where an opaque window would flash black.
    let w = WebviewWindowBuilder::new(app, label, WebviewUrl::App(format!("{label}.html").into()))
        .title(if card { "Mac_into_pc screenshot" } else { "Mac_into_pc: choose an area" })
        .inner_size(CARD_W + 2.0 * SIDE, 240.0)
        .decorations(false)
        .skip_taskbar(true)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .transparent(true)
        .background_color(tauri::window::Color(0, 0, 0, 0))
        .always_on_top(true)
        .shadow(false)
        .focusable(!card)
        .focused(false)
        .visible(false)
        .data_directory(app.state::<AppState>().dir.join("webview"))
        .additional_browser_args(windows_ui::BROWSER)
        .disable_drag_drop_handler()
        .browser_accelerator_keys(false)
        .general_autofill_enabled(false)
        .on_navigation(windows_ui::allowed)
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .build()?;
    if let Some(h) = windows_ui::hwnd(&w) {
        windows_ui::attribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND);
        windows_ui::attribute(h, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
        if card {
            let raw = h.0 as isize;
            w.run_on_main_thread(move || unsafe {
                let h = HWND(raw as *mut _);
                if !SetWindowSubclass(h, Some(card_proc), 1, 0).as_bool() { state::log("the screenshot card could not be set up"); }
                SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE)); // card_proc adds its styles
            })?;
        }
    }
    if !card {
        let app = app.clone();
        w.on_window_event(move |e| {
            let closed = match e {
                WindowEvent::Focused(true) => {
                    if let Some(f) = lock(&FROZEN).as_mut().and_then(|f| f.front.as_mut()) { f.held = true; }
                    return;
                }
                WindowEvent::Focused(false) => false,
                WindowEvent::CloseRequested { .. } => true, // Alt+F4; windows_ui hides the window
                _ => return,
            };
            let Some((v, _)) = open_now() else { return };
            let app = app.clone();
            crate::background::aside(move || {
                // The focus also moves inside the window, from its frame to its page.
                std::thread::sleep(EMPTIED);
                let ours = app.get_webview_window(OVERLAY).as_ref().and_then(windows_ui::hwnd);
                let front = ours.is_some_and(|h| h.0 as isize == in_front());
                let same = open_now().is_some_and(|(n, _)| n == v);
                if same && (closed || !front) { give_up(&app); }
            });
        });
    }
    Ok(w)
}

/// Never takes the focus from the app in front and never shows up in Alt+Tab, whatever styles tao writes.
unsafe extern "system" fn card_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match msg {
        WM_STYLECHANGING if wp.0 as i32 == GWL_EXSTYLE.0 && lp.0 != 0 => {
            let s = &mut *(lp.0 as *mut STYLESTRUCT);
            s.styleNew = (s.styleNew | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) & !WS_EX_APPWINDOW.0;
        }
        WM_WINDOWPOSCHANGING if lp.0 != 0 => (*(lp.0 as *mut WINDOWPOS)).flags |= SWP_NOACTIVATE,
        _ => {}
    }
    DefSubclassProc(h, msg, wp, lp)
}

// ---------- shortcuts ----------
/// The key, whether Ctrl belongs to it, and what it does.
const KEYS: [(char, bool, &str); 5] = [('3', false, "screen"), ('4', false, "area"), ('3', true, "screen"), ('4', true, "area"), ('5', false, "bar")];

/// One key for the whole of Windows: what is held with it, its code, and what to log when another program has it.
struct Key { with: HOT_KEY_MODIFIERS, code: u32, taken: String }

fn shortcuts() -> Vec<Key> {
    KEYS.iter()
        .map(|&(key, ctrl, _)| Key {
            with: MOD_ALT | MOD_SHIFT | MOD_NOREPEAT | if ctrl { MOD_CONTROL } else { Default::default() },
            code: key as u32,
            taken: format!("{}Alt+Shift+{key} is taken by another program, so it takes no screenshot.", if ctrl { "Ctrl+" } else { "" }),
        })
        .collect()
}
fn hold_shortcuts(app: &AppHandle) -> Result<Keys, NoKeys> {
    let app = app.clone();
    Keys::hold(shortcuts(), move |i| {
        let Some(&(_, copy, mode)) = KEYS.get(i) else { return };
        let app = app.clone();
        crate::background::aside(move || {
            if let Err(e) = begin(&app, mode, copy) { let _ = finish(&app, Err(e), copy); }
        });
    })
}

/// Some of the keys work: the switch stays on, and the settings window names the others.
fn taken_words(taken: &[usize]) -> String {
    let names: Vec<_> = taken.iter().filter_map(|i| KEYS.get(*i)).map(|(key, ctrl, _)| format!("{}Alt+Shift+{key}", if *ctrl { "Ctrl+" } else { "" })).collect();
    format!("{}. Another program uses {}.", names.join(", "), if names.len() == 1 { "it" } else { "them" })
}

fn esc() -> Vec<Key> {
    vec![Key { with: MOD_NOREPEAT, code: VK_ESCAPE.0 as u32, taken: "Esc is taken by another program, so only the page itself hears it.".into() }]
}
fn hold_esc(app: &AppHandle) -> Option<Keys> {
    let app = app.clone();
    Keys::hold(esc(), move |_| {
        let app = app.clone();
        crate::background::aside(move || give_up(&app));
    }).ok()
}

/// Keys that are ours until this is dropped. They live on a thread of their own.
/// `taken`: the places in the list of those another program has.
struct Keys { thread: u32, taken: Vec<usize>, end: Option<std::thread::JoinHandle<()>> }
/// All of them are taken, or the PC was too busy to answer: then the thread that still asks, which may hold them for a moment.
enum NoKeys { Taken, NoAnswer(Option<std::thread::JoinHandle<()>>) }
/// The keys of this thread, given back however it ends.
struct Held(Vec<i32>);
impl Drop for Held {
    fn drop(&mut self) { for id in &self.0 { let _ = unsafe { UnregisterHotKey(None, *id) }; } }
}
impl Keys {
    /// `pressed` gets the place of the key in the list and must not wait.
    fn hold(keys: Vec<Key>, pressed: impl Fn(usize) + Send + 'static) -> Result<Keys, NoKeys> {
        let (tx, rx) = sync_channel(0); // 0: "sent" means that somebody has it
        let work = move || unsafe {
            let (mut held, mut taken) = (Held(Vec::new()), Vec::new());
            for (id, key) in (1..).zip(&keys) {
                if RegisterHotKey(None, id, key.with, key.code).is_ok() { held.0.push(id); } else { state::log(&key.taken); taken.push(id as usize - 1); }
            }
            let any = !held.0.is_empty();
            // Nobody waits for the answer any more: nobody would give the keys back either.
            if tx.send(any.then(|| (GetCurrentThreadId(), taken))).is_err() || !any { return; }
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                if m.message == WM_HOTKEY { if let Some(i) = m.wParam.0.checked_sub(1) { pressed(i); } }
            }
        };
        let end = std::thread::Builder::new().spawn(work).map_err(|_| NoKeys::NoAnswer(None))?;
        match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(Some((thread, taken))) => Ok(Keys { thread, taken, end: Some(end) }),
            Ok(None) => Err(NoKeys::Taken),
            Err(_) => Err(NoKeys::NoAnswer(Some(end))),
        }
    }
}
impl Drop for Keys {
    fn drop(&mut self) {
        // Waits until the keys are free, or taking them again at once would find them taken.
        let told = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) }.is_ok();
        if let Some(end) = self.end.take().filter(|_| told) { let _ = end.join(); }
    }
}

/// The shortcuts follow the setting while Mac_into_pc runs. A `--safe` run has none.
pub fn start(app: &AppHandle) {
    if app.state::<AppState>().safe { return; }
    let (tx, rx) = channel();
    let _ = tx.send(());
    crate::native::hear(app, "settings-changed", move |_| { let _ = tx.send(()); });
    let app = app.clone();
    crate::background::aside(move || {
        let mut keys = Err(NoKeys::Taken);
        let mut busy = false; // no answer the last time: asked again by itself
        let next = |busy: bool| if busy { rx.recv_timeout(Duration::from_secs(20)) != Err(RecvTimeoutError::Disconnected) } else { rx.recv().is_ok() };
        while next(busy) {
            let want = lock(&app.state::<AppState>().settings).screenshots;
            busy = false;
            if !want && keys.is_ok() { keys = Err(NoKeys::Taken); }
            if !want { continue; }
            let still_asks = matches!(&keys, Err(NoKeys::NoAnswer(Some(t))) if !t.is_finished());
            if keys.is_err() && !still_asks { keys = hold_shortcuts(&app); } // else only said again: off and on in one go leaves the row without its words
            match &keys {
                Err(NoKeys::NoAnswer(_)) => { busy = true; crate::settings::idles(&app, &["screenshots"], "Windows is busy. Mac_into_pc keeps trying."); }
                Err(NoKeys::Taken) => crate::settings::refused(&app, &["screenshots"], "Other programs use the screenshot keys.".into()),
                Ok(k) if k.taken.is_empty() => crate::settings::runs(&app, &["screenshots"]),
                Ok(k) => crate::settings::idles(&app, &["screenshots"], &taken_words(&k.taken)),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    const M: Rect = Rect { x: 0, y: 0, w: 1920, h: 1080 };
    const AT: SYSTEMTIME = SYSTEMTIME { wYear: 2026, wMonth: 12, wDayOfWeek: 2, wDay: 22, wHour: 14, wMinute: 5, wSecond: 33, wMilliseconds: 7 };
    fn css(x: f64, y: f64, w: f64, h: f64) -> CssRect { CssRect { x, y, w, h } }
    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect { Rect { x, y, w, h } }
    /// 3 x 2: the first line red, green, blue, the second white, black, grey.
    fn sample() -> Pixels {
        Pixels { w: 3, h: 2, rgba: [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 255, 255], [0, 0, 0, 255], [90, 90, 90, 255]].concat() }
    }

    #[test]
    fn keys_of_another_program_are_named() {
        assert_eq!(taken_words(&[0]), "Alt+Shift+3. Another program uses it.");
        assert_eq!(taken_words(&[1, 2, 3]), "Alt+Shift+4, Ctrl+Alt+Shift+3, Ctrl+Alt+Shift+4. Another program uses them.");
    }

    #[test]
    fn names_of_files() {
        assert_eq!(name(&AT, 1), "Screenshot 2026-12-22 at 14.05.33.png");
        assert_eq!(name(&AT, 2), "Screenshot 2026-12-22 at 14.05.33 2.png");
    }

    #[test]
    fn a_file_is_never_replaced_and_nothing_is_left_behind() {
        let root = std::env::temp_dir().join(format!("mac_into_pc-shots-{}", std::process::id()));
        let dir = root.join("Screenshots");
        let texts = ["one", "two", "six"];
        let saved: Vec<PathBuf> = texts.iter().map(|t| save(&dir, &AT, t.as_bytes()).expect("saved")).collect();
        assert_eq!(saved, [1, 2, 3].map(|n| dir.join(name(&AT, n))));
        for (p, text) in saved.iter().zip(texts) { assert_eq!(std::fs::read(p).unwrap(), text.as_bytes()); }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3, "no half-written file");
        let inside_a_file = saved[0].join("x");
        assert_eq!(save(&inside_a_file, &AT, b"x"), Err("The screenshot could not be saved.".into()));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_window_is_offered_with_the_part_that_is_on_the_monitor() {
        let m = rect(1920, 0, 1920, 1080);
        let at = |r| shape("A".into(), r, m, 1.5).map(|s| (s.x, s.y, s.w, s.h));
        assert_eq!(at(rect(2070, 150, 300, 600)), Some((100.0, 100.0, 200.0, 400.0)));
        assert_eq!(at(rect(1770, -30, 300, 180)), Some((0.0, 0.0, 100.0, 100.0)), "over the edge");
        assert_eq!(at(rect(100, 100, 600, 600)), None, "on the other monitor");
    }

    #[test]
    fn an_area_at_scale_one_and_a_half() {
        let at = |a| real(a, 1.5, 1920, 1080);
        assert_eq!(at(css(100.0, 50.0, 640.0 / 1.5, 240.0)), Some(rect(150, 75, 640, 360)));
        assert_eq!(at(css(0.0, 0.0, 1280.0, 720.0)), Some(rect(0, 0, 1920, 1080)), "everything");
        assert_eq!(at(css(-20.0, 700.0, 100.0, 100.0)), Some(rect(0, 1050, 120, 30)), "cut at the edges");
        // The page rounds the edges to whole pixels and sends them divided by 1.5: they must come back as they were.
        for (x, w) in [(1, 7), (333, 1001), (1913, 7), (150, 5)] {
            assert_eq!(at(css(x as f64 / 1.5, 0.0, w as f64 / 1.5, 10.0)), Some(rect(x, 0, w, 15)), "{x} {w}");
        }
        for bad in [css(5.0, 5.0, 0.0, 9.0), css(5.0, 5.0, -3.0, 9.0), css(f64::NAN, 0.0, 9.0, 9.0), css(0.0, 0.0, f64::INFINITY, 9.0), css(2000.0, 0.0, 9.0, 9.0)] {
            assert_eq!(at(bad), None);
        }
    }

    #[test]
    fn the_png_decodes_to_the_same_pixels() {
        let img = image::load_from_memory(&png(&sample()).unwrap()).expect("a picture").into_rgba8();
        assert_eq!((img.width(), img.height(), img.into_raw()), (3, 2, sample().rgba));
    }

    #[test]
    fn the_bitmap_for_the_clipboard_is_a_bmp_without_its_first_header() {
        let d = dib(&sample());
        assert_eq!(d.len(), 40 + 2 * 12, "lines are padded to four bytes");
        let mut file = b"BM".to_vec();
        for n in [14 + d.len() as u32, 0, 54] { file.extend_from_slice(&n.to_le_bytes()); }
        file.extend_from_slice(&d);
        assert_eq!(image::load_from_memory(&file).expect("a picture").into_rgba8().into_raw(), sample().rgba);
    }

    #[test]
    fn the_card_sits_in_the_corner_and_above_a_wide_dock() {
        assert_eq!(card_height((1920, 1080)), 126.0 + 8.0);
        assert_eq!((card_height((3000, 10)), card_height((10, 3000)), card_height((0, 0))), (64.0, 176.0, 60.0));
        assert_eq!(card_place(M, 1.5, 176.0, &[]), rect(1920 - 36 - 348, 1080 - 36 - 264, 348, 264));
        let narrow = rect(600, 960, 700, 110);
        assert_eq!(card_place(M, 1.5, 176.0, &[narrow]).y, 780, "the dock is not in its way");
        let wide = rect(200, 960, 1600, 110);
        assert_eq!(card_place(M, 1.5, 176.0, &[narrow, wide]).y, 960 - 36 - 264);
        assert_eq!(card_place(Rect { h: 200, ..M }, 1.5, 176.0, &[]).y, 0, "never above the screen");
    }

    #[test]
    fn the_card_stays_six_seconds_and_as_long_as_the_mouse_is_on_it() {
        let after = |mut left: Duration, steps: u32, over: bool| {
            for _ in 0..steps { left = stays(left, over); }
            left
        };
        assert!(!after(CARD_STAYS, 29, false).is_zero() && after(CARD_STAYS, 30, false).is_zero());
        assert_eq!(after(CARD_STAYS, 500, true), CARD_STAYS);
        assert_eq!(after(STEP, 500, true), CARD_LINGERS, "not gone at once when the mouse leaves");
    }

    #[test]
    fn the_shortcuts() {
        assert_eq!(KEYS.map(|k| k.0 as u32), [0x33, 0x34, 0x33, 0x34, 0x35], "the codes of the keys 3, 4 and 5");
        assert!(KEYS.iter().all(|k| matches!(k.2, "screen" | "area" | "bar")));
        let with: Vec<bool> = shortcuts().iter().map(|k| k.with.0 & MOD_CONTROL.0 != 0).collect();
        assert_eq!(with, [false, false, true, true, false]);
        assert!(shortcuts().iter().all(|k| k.with.0 & (MOD_ALT | MOD_SHIFT).0 == (MOD_ALT | MOD_SHIFT).0));
        let esc = esc();
        assert_eq!((esc.len(), esc[0].code, esc[0].with), (1, 0x1B, MOD_NOREPEAT), "Esc alone, nothing held with it");
    }

    #[test]
    fn an_overlay_is_stuck_until_its_page_shows_the_picture_and_after_it_was_asked_to_go() {
        let unasked = || -> bool { panic!("an open overlay needs no look at the window") };
        assert!(stuck(Some((7, false)), 7, false, unasked), "no picture");
        assert!(!stuck(Some((7, true)), 7, false, unasked), "in use, for as long as the user likes");
        assert!(stuck(Some((7, true)), 7, true, unasked) && stuck(Some((7, false)), 7, true, unasked), "asked to end, still open");
        for taken in [false, true] {
            assert!(!stuck(Some((8, false)), 7, taken, unasked), "a newer one has its own watchdog");
            assert!(!stuck(None, 7, taken, || false), "closed");
            assert!(stuck(None, 7, taken, || true), "closed, but its window is still there");
        }
    }

    #[test]
    fn an_overlay_without_the_focus_goes_when_another_window_comes_to_the_front() {
        const OURS: isize = 1;
        let never = Front { before: 50, held: false };
        assert!(!never.left_behind(50, OURS), "Windows left the old window in front: the mouse still works");
        assert!(never.left_behind(60, OURS));
        assert!(!never.left_behind(OURS, OURS) && !never.left_behind(0, OURS));
        let had = Front { before: 50, held: true };
        assert!(had.left_behind(50, OURS) && had.left_behind(60, OURS), "back to the old window counts too");
        assert!(!had.left_behind(OURS, OURS) && !had.left_behind(0, OURS));
    }
}
