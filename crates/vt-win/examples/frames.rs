//! Three windows of our own with the Mac look, for 10 seconds: one with a normal title bar, one that draws its own, and one
//! that goes by the place of a click alone, as Chromium programs do. Clicks are posted to our own windows; the mouse stays.
//! No other window is touched. `cargo run -p vt-win --example frames -- C:/folder/frames.png`
//! With `restore` instead of a file: only takes back what an earlier run of any process left behind.
use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::time::{Duration, Instant};
use vt_win::Rect;
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::*;

/// What the third window took for a click on its close button, all other presses and releases it got, and what it was asked
/// to do by the system menu.
static CLOSED: AtomicU32 = AtomicU32::new(0);
static PRESSES: AtomicU32 = AtomicU32::new(0);
static ASKED: AtomicU32 = AtomicU32::new(0);

const OWN: PCWSTR = w!("MacIntoPcFramesOwnBar");

fn css(h: HWND, n: i32) -> i32 {
    n * unsafe { GetDpiForWindow(h) } as i32 / 96
}

unsafe extern "system" fn on_message(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let kind = GetWindowLongPtrW(h, GWLP_USERDATA);
        let own = kind != 0;
        match msg {
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_NCLBUTTONDOWN | WM_NCLBUTTONUP | WM_NCLBUTTONDBLCLK if kind == 2 => {
                PRESSES.fetch_add(1, SeqCst);
                let mut p = windows::Win32::Foundation::POINT { x: lp.0 as i16 as i32, y: (lp.0 >> 16) as i16 as i32 };
                if !matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONUP) {
                    let _ = ScreenToClient(h, &mut p);
                }
                let mut r = RECT::default();
                let _ = GetClientRect(h, &mut r);
                // The place alone counts, whatever the message says.
                if (r.right - css(h, 46)..r.right).contains(&p.x) && (0..css(h, 40)).contains(&p.y) {
                    CLOSED.fetch_add(1, SeqCst);
                }
                return LRESULT(0);
            }
            WM_SYSCOMMAND if kind == 2 => {
                ASKED.store(wp.0 as u32, SeqCst);
                return LRESULT(0);
            }
            WM_NCCALCSIZE if wp.0 != 0 && own => {
                // The inside goes up to the upper edge: no title bar of Windows.
                let r = lp.0 as *mut RECT;
                let top = (*r).top;
                let done = DefWindowProcW(h, msg, wp, lp);
                (*r).top = top;
                return done;
            }
            WM_NCHITTEST if own => {
                let mut r = RECT::default();
                let _ = GetClientRect(h, &mut r);
                let mut p = windows::Win32::Foundation::POINT { x: lp.0 as i16 as i32, y: (lp.0 >> 16) as i16 as i32 };
                let _ = ScreenToClient(h, &mut p);
                if (0..css(h, 40)).contains(&p.y) && (0..r.right).contains(&p.x) {
                    let hit = [HTCLOSE, HTMAXBUTTON, HTMINBUTTON].get(((r.right - 1 - p.x) / css(h, 46)) as usize).copied();
                    return LRESULT(hit.unwrap_or(HTCAPTION) as isize);
                }
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                let mut r = RECT::default();
                let _ = GetClientRect(h, &mut r);
                let fill = |r: RECT, c: u32| {
                    let brush = CreateSolidBrush(COLORREF(c));
                    FillRect(dc, &r, brush);
                    let _ = DeleteObject(brush.into());
                };
                fill(r, 0xffffff);
                if own {
                    fill(RECT { bottom: css(h, 40), ..r }, 0x503c32);
                    // Loud colours: whatever the lights leave open is seen at once.
                    for (i, c) in [0xff00ff, 0xffff00, 0x00ffff].into_iter().enumerate() {
                        let right = r.right - css(h, 46) * i as i32;
                        fill(RECT { left: right - css(h, 46), right, top: 0, bottom: css(h, 40) }, c);
                    }
                }
                let _ = EndPaint(h, &ps);
                return LRESULT(0);
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(h, msg, wp, lp)
    }
}

unsafe extern "system" fn on_ctrl_c(_: u32) -> BOOL {
    vt_win::frames::restore_all();
    false.into()
}

fn open(class: PCWSTR, title: PCWSTR, (x, y): (i32, i32), kind: isize) -> windows::core::Result<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        // On top, so that nothing of others gets into the picture.
        let h = CreateWindowExW(WS_EX_TOPMOST, class, title, WS_OVERLAPPEDWINDOW, x, y, 760, 360, None, None, Some(instance), None)?;
        SetWindowLongPtrW(h, GWLP_USERDATA, kind);
        SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED | SWP_SHOWWINDOW)?;
        Ok(h)
    }
}

/// The part of the screen where a window is, with everything that lies on it: red, green, blue.
fn picture(h: HWND) -> Option<(usize, usize, Vec<u8>)> {
    unsafe {
        let mut r = RECT::default();
        DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32).ok()?;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let screen = GetDC(None);
        let (dc, bitmap) = (CreateCompatibleDC(Some(screen)), CreateCompatibleBitmap(screen, w, h));
        let old = SelectObject(dc, bitmap.into());
        let done = BitBlt(dc, 0, 0, w, h, Some(screen), r.left, r.top, SRCCOPY | CAPTUREBLT).is_ok();
        SelectObject(dc, old);
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..info.bmiHeader };
        let mut bits = vec![0u8; (w * h * 4) as usize];
        let lines = GetDIBits(dc, bitmap, 0, h as u32, Some(bits.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        let rgb = bits.as_chunks::<4>().0.iter().flat_map(|c| [c[2], c[1], c[0]]).collect();
        (done && lines == h).then_some((w as usize, h as usize, rgb))
    }
}

/// One under the other, as a PNG without compression.
fn png(parts: &[(usize, usize, Vec<u8>)]) -> Vec<u8> {
    let w = parts.iter().map(|p| p.0).max().unwrap_or(1);
    let mut raw = Vec::new();
    for (pw, _, rgb) in parts {
        for row in rgb.chunks(pw * 3) {
            raw.push(0);
            raw.extend_from_slice(row);
            raw.resize(raw.len() + (w - pw) * 3, 128);
        }
    }
    let h = raw.len() / (w * 3 + 1);
    let bit = |c: u32| if c & 1 == 1 { (c >> 1) ^ 0xedb8_8320 } else { c >> 1 };
    let crc = |d: &[u8]| !d.iter().fold(!0u32, |c, &b| (0..8).fold(c ^ b as u32, |c, _| bit(c)));
    let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), &v| ((a + v as u32) % 65521, (b + a + v as u32) % 65521));
    let mut data = vec![0x78, 1];
    let count = raw.chunks(65535).count();
    for (i, part) in raw.chunks(65535).enumerate() {
        let n = part.len() as u16;
        data.push((i + 1 == count) as u8);
        data.extend(n.to_le_bytes());
        data.extend((!n).to_le_bytes());
        data.extend_from_slice(part);
    }
    data.extend(((b << 16) | a).to_be_bytes());
    let head = [&(w as u32).to_be_bytes()[..], &(h as u32).to_be_bytes(), &[8, 2, 0, 0, 0]].concat();
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    for (name, content) in [("IHDR", head), ("IDAT", data), ("IEND", Vec::new())] {
        let body = [name.as_bytes(), &content].concat();
        out.extend((content.len() as u32).to_be_bytes());
        out.extend_from_slice(&body);
        out.extend(crc(&body).to_be_bytes());
    }
    out
}

fn report(name: &str, h: HWND) {
    let raw = h.0 as i64;
    println!("{name}: {}", vt_win::frames::describe(raw));
    let Some(m) = vt_win::lights::measured(raw) else { return println!("  no lights") };
    println!("  lights at the {}", if m.normal { "left" } else { "right" });
    println!("  covered  {:?}\n  Windows  {:?}\n  hit test {:?}", m.covered, m.told, m.answered);
    let inside = |r: &Rect| r.x >= m.covered.x && r.x + r.w <= m.covered.x + m.covered.w + 2;
    println!("  all buttons covered: {}", m.answered.as_ref().or(m.told.as_ref()).is_some_and(inside));
}

fn wait(ms: u32) {
    unsafe {
        let timer = SetTimer(None, 0, ms, None);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            // Windows has timers without a window on this thread as well.
            if m.message == WM_TIMER && m.hwnd.is_invalid() && m.wParam.0 == timer {
                break;
            }
            DispatchMessageW(&m);
        }
        let _ = KillTimer(None, timer);
    }
}

fn send(overlay: HWND, msg: u32, keys: usize, x: i32, y: i32) {
    let _ = unsafe { PostMessageW(Some(overlay), msg, WPARAM(keys), LPARAM((y << 16 | x) as isize)) };
}

/// The overlay on a window, and its size.
fn overlay(h: HWND) -> Option<(HWND, i32, i32)> {
    let o = HWND(vt_win::lights::overlay(h.0 as i64)? as *mut core::ffi::c_void);
    let mut r = RECT::default();
    unsafe { GetClientRect(o, &mut r) }.ok()?;
    Some((o, r.right, r.bottom))
}

/// All around the lights of the window that closes by the place of a click.
fn clicks(h: HWND) {
    let Some((o, w, high)) = overlay(h) else { return println!("clicks: there is no overlay") };
    for (name, x, y) in [("outer 8 px", w - 4, high / 2), ("above the lights", w - css(h, 20), 1), ("below the lights", w - css(h, 20), high - 2)] {
        [&CLOSED, &PRESSES, &ASKED].iter().for_each(|n| n.store(0, SeqCst));
        send(o, WM_LBUTTONDOWN, 1, x, y);
        send(o, WM_LBUTTONUP, 0, x, y);
        send(o, WM_RBUTTONDOWN, 2, x, y);
        send(o, WM_RBUTTONUP, 0, x, y);
        wait(150);
        let (closed, presses, asked) = (CLOSED.load(SeqCst), PRESSES.load(SeqCst), ASKED.load(SeqCst));
        println!("click {name}: closed it {}, presses it got {presses}, asked for {asked:#x}", closed > 0);
    }
    ASKED.store(0, SeqCst);
    let red = w - css(h, 13 + 14 * 2 + 9 * 2 + 7);
    send(o, WM_LBUTTONDOWN, 1, red, high / 2);
    send(o, WM_LBUTTONUP, 0, red, high / 2);
    wait(150);
    println!("click on red: asked to close {}", ASKED.load(SeqCst) == SC_CLOSE);
}

/// A pull while the real button is up: for the window it is the same as a late start after the release. It must not stick.
fn late_start(h: HWND) {
    let Some((o, w, high)) = overlay(h) else { return println!("late start: there is no overlay") };
    let (raw, thread) = (h.0 as i64, unsafe { GetWindowThreadProcessId(h, None) });
    // This thread is inside the move until it ends, so another one looks, and ends it when nobody does.
    let watch = std::thread::spawn(move || {
        let h = HWND(raw as *mut core::ffi::c_void);
        let moving = || {
            let mut i = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
            unsafe { GetGUIThreadInfo(thread, &mut i) }.is_ok() && i.flags.contains(GUI_INMOVESIZE)
        };
        let begin = Instant::now();
        let mut since = None;
        while begin.elapsed() < Duration::from_millis(1500) {
            match (since, moving()) {
                (None, true) => since = Some(Instant::now()),
                (Some(t), false) => return println!("late start: the window was let go after {} ms", Instant::elapsed(&t).as_millis()),
                _ => {}
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        println!("late start: {}", if since.is_some() { "THE WINDOW STICKS" } else { "the window did not begin to move" });
        for (msg, key) in [(WM_LBUTTONUP, 0), (WM_KEYDOWN, 27), (WM_CANCELMODE, 0)] {
            if moving() {
                let _ = unsafe { PostMessageW(Some(h), msg, WPARAM(key), LPARAM(0)) };
                std::thread::sleep(Duration::from_millis(300));
            }
        }
    });
    let (x, y) = (w - css(h, 60), high / 2);
    send(o, WM_LBUTTONDOWN, 1, x, y);
    send(o, WM_MOUSEMOVE, 1, x + css(h, 20), y);
    let until = Instant::now() + Duration::from_millis(600);
    while Instant::now() < until {
        wait(100);
    }
    let _ = watch.join();
}

fn main() -> Result<(), String> {
    let text = |e: windows::core::Error| e.to_string();
    let file = std::env::args().nth(1).ok_or("Give the file for the picture, or restore.")?;
    if file == "restore" {
        vt_win::frames::restore_all();
        return Ok(());
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = SetConsoleCtrlHandler(Some(on_ctrl_c), true);
        let class = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: GetModuleHandleW(None).map_err(text)?.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).map_err(text)?,
            hIcon: LoadIconW(None, IDI_APPLICATION).map_err(text)?,
            lpszClassName: OWN,
            ..Default::default()
        };
        RegisterClassW(&class);
    }
    let windows = [
        ("normal title bar", open(OWN, w!("Quarter report & notes.txt - Example"), (60, 160), 0).map_err(text)?),
        ("own title bar", open(OWN, w!("Draws its own"), (860, 160), 1).map_err(text)?),
        ("goes by the place", open(OWN, w!("Like Chromium"), (860, 540), 2).map_err(text)?),
    ];
    let raw = windows.map(|(_, h)| h.0 as i64);
    let frames = vt_win::frames::start_on(&raw)?;
    let lights = raw.iter().map(|&h| vt_win::lights::start(Some(h))).collect::<Result<Vec<_>, _>>()?;
    let pictures = RefCell::new(Vec::new());
    // Each of them in front once.
    for (_, front) in windows.iter() {
        let _ = unsafe { SetForegroundWindow(*front) };
        wait(2200);
        for (name, h) in &windows {
            let m = vt_win::lights::measured(h.0 as i64);
            let (visible, order) = m.map_or((false, false), |m| (m.visible, m.in_order));
            println!("picture of {name}: overlay visible {visible}, right above its window {order}, {}", vt_win::frames::describe(h.0 as i64));
            pictures.borrow_mut().extend(picture(*h));
        }
    }
    windows.iter().for_each(|(name, h)| report(name, *h));
    clicks(windows[2].1);
    late_start(windows[0].1);
    println!("refused: {}", frames.refused());
    let begin = std::time::Instant::now();
    drop(lights);
    drop(frames);
    println!("taken back in {} ms", begin.elapsed().as_millis());
    windows.iter().for_each(|(name, h)| println!("after, {name}: {}", vt_win::frames::describe(h.0 as i64)));
    for (_, h) in windows {
        let _ = unsafe { DestroyWindow(h) };
    }
    let pictures = pictures.into_inner();
    if pictures.is_empty() {
        return Err("There is no picture.".into());
    }
    std::fs::write(&file, png(&pictures)).map_err(|e| format!("The picture was not written: {e}"))?;
    println!("picture: {file}");
    Ok(())
}
