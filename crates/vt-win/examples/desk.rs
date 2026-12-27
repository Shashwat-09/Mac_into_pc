//! A plain blue window of its own behind the desktop icons, for 6 seconds. Prints the desktop before, during and after.
//! Also whether our keyboard and focus are parted from Explorer's, without which a hung Explorer would freeze Mac_into_pc.
//! On Ctrl+C the window goes with the program, and the wallpaper is there again.
use std::sync::atomic::{AtomicIsize, Ordering::SeqCst};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::CreateSolidBrush;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;

/// A second window of ours, never shown.
static SECOND: AtomicIsize = AtomicIsize::new(0);
const MEASURE: u32 = WM_APP + 1;

unsafe extern "system" fn on_message(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        // From our other thread, once the window is off the desktop again.
        WM_APP => {
            let _ = unsafe { DestroyWindow(h) };
        }
        // Only asked for once the two are parted: else this would take the focus from Explorer.
        MEASURE => {
            let (seen, t) = (unsafe { GetFocus() }, Instant::now());
            let _ = unsafe { SetFocus(Some(HWND(SECOND.load(SeqCst) as _))) };
            println!("focus that our thread sees: {seen:?} (null: none of Explorer's); between our own windows it took {} us", t.elapsed().as_micros());
        }
        _ => return unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
    LRESULT(0)
}

fn main() -> Result<(), String> {
    let text = |e: windows::core::Error| e.to_string();
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        println!("before:\n{}\n", vt_win::desk::describe());
        let instance = GetModuleHandleW(None).map_err(text)?.into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: instance,
            hbrBackground: CreateSolidBrush(COLORREF(0x00B0_7030)),
            lpszClassName: w!("MacIntoPcDeskExample"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let title = w!("Behind the icons");
        let h = CreateWindowExW(WINDOW_EX_STYLE(0), class.lpszClassName, title, WS_POPUP, 0, 0, 100, 100, None, None, Some(instance), None)
            .map_err(text)?;
        let raw = h.0 as i64;
        let second = CreateWindowExW(WS_EX_TOOLWINDOW, class.lpszClassName, None, WS_POPUP, 0, 0, 10, 10, None, None, Some(instance), None)
            .map_err(text)?;
        SECOND.store(second.0 as isize, SeqCst);
        // As in Mac_into_pc: the window belongs to one thread, and another one moves it.
        let worker = std::thread::spawn(move || {
            let put = vt_win::desk::put_behind_icons(raw);
            println!("put: {put}\nduring:\n{}\n", vt_win::desk::describe());
            if put {
                // `put` has parted them already, so Ok(false) is the good answer: nothing was left to part.
                let joined = vt_win::desk::keep_apart(raw);
                println!("still joined with Explorer after put: {joined:?}");
                if joined.is_ok() {
                    SendMessageW(HWND(raw as _), MEASURE, None, None);
                }
            }
            for second in 1..=6 {
                if !put {
                    break;
                }
                std::thread::sleep(Duration::from_secs(1));
                let (there, joined) = (vt_win::desk::still_there(raw), vt_win::desk::keep_apart(raw));
                println!("after {second} s still there: {there}, joined again: {joined:?}, desktop covered: {}", vt_win::desk::covered());
            }
            vt_win::desk::take_out(raw);
            println!("\ntaken out, still there: {}\nafter:\n{}", vt_win::desk::still_there(raw), vt_win::desk::describe());
            let _ = PostMessageW(Some(HWND(raw as _)), WM_APP, WPARAM(0), LPARAM(0));
            put
        });
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            DispatchMessageW(&m);
        }
        match worker.join() {
            Ok(true) => Ok(()),
            _ => Err("The window could not be put behind the icons.".into()),
        }
    }
}
