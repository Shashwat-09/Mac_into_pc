//! Tries glass on ONE window that is named by its handle, and prints what Windows answered.
//! `cargo run -p vt-win --example glassy -- <hwnd> <way> [seconds]`
//! hwnd: 123456 or 0x1e240. Ways: tint, tint-dark (the title bar in the grey of the tint too), off (takes off ours and any accent).
//! At most 15 seconds, 6 when not said. Everything is put back at the end and on Ctrl+C. The pictures it compares are taken from
//! the screen: the window must be in front, still, and nothing may lie on it.
use std::sync::atomic::{AtomicI64, Ordering::SeqCst};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use vt_win::glassy::{accent_off, apply, describe, judge, undo, Answer, Way};
use vt_win::shot::{screen, Pixels};
use vt_win::Rect;
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};

static WINDOW: AtomicI64 = AtomicI64::new(0);
/// Held while a way is put on or taken off. Ctrl+C keeps it, so nothing is put on after its undo.
static BUSY: Mutex<()> = Mutex::new(());

unsafe extern "system" fn on_ctrl_c(_: u32) -> BOOL {
    std::mem::forget(BUSY.lock().unwrap_or_else(PoisonError::into_inner));
    undo(WINDOW.load(SeqCst));
    false.into() // and now Windows ends the program
}

struct Back;
impl Drop for Back {
    fn drop(&mut self) {
        let _busy = BUSY.lock().unwrap_or_else(PoisonError::into_inner);
        undo(WINDOW.load(SeqCst));
    }
}

fn picture(h: HWND) -> Option<Pixels> {
    let mut r = RECT::default();
    unsafe { DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32) }.ok()?;
    screen(Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top })
}

/// How much of the window looks different, in hundredths of it.
fn compare(before: &Option<Pixels>, now: &Option<Pixels>) -> String {
    let (Some(a), Some(b)) = (before, now) else { return "no picture".into() };
    if (a.w, a.h) != (b.w, b.h) {
        return "the window has another size".into();
    }
    let differs = |(a, b): (&[u8; 4], &[u8; 4])| a[..3].iter().zip(&b[..3]).any(|(a, b)| a.abs_diff(*b) > 6);
    let count = a.rgba.as_chunks().0.iter().zip(b.rgba.as_chunks().0).filter(|&p| differs(p)).count();
    format!("{:.1} % of it", count as f64 * 100.0 / (a.w as f64 * a.h as f64).max(1.0))
}

fn say(a: &Answer) {
    let text = a.result.as_ref().map_or_else(|e| format!("{:#010x} {}", e.code().0, e.message()), |_| "ok".into());
    println!("  {}: {text}", a.call);
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(window), Some(way)) = (args.first(), args.get(1)) else {
        return Err("Say <hwnd> <way> [seconds]. The ways are at the top of examples/glassy.rs.".into());
    };
    let hwnd = match window.strip_prefix("0x") {
        Some(hex) => i64::from_str_radix(hex, 16),
        None => window.parse(),
    }
    .map_err(|_| "The handle is no number.")?;
    let seconds = args.get(2).map_or(Ok(6.0), |s| s.parse::<f64>()).map_err(|_| "The seconds are no number.")?;
    let seconds = if seconds.is_finite() { seconds.clamp(1.5, 15.0) } else { 6.0 } - 1.0; // one for the look at the end
    let h = HWND(hwnd as *mut core::ffi::c_void);
    let way = match way.as_str() {
        "off" => None,
        one => Some(Way::named(one).ok_or("There is no such way.")?),
    };

    WINDOW.store(hwnd, SeqCst);
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        SetConsoleCtrlHandler(Some(on_ctrl_c), true).map_err(|e| e.to_string())?;
    }
    let (fits, seen) = judge(hwnd);
    println!("{seen}");
    if !fits {
        return Err("The rules never allow glass on this window, so there is no trial either.".into());
    }
    let _back = Back;
    let first = picture(h);
    println!("before: {}", describe(hwnd));
    match way {
        None => say(&accent_off(hwnd)),
        Some(way) => {
            {
                let _busy = BUSY.lock().unwrap_or_else(PoisonError::into_inner);
                apply(hwnd, way)?.iter().for_each(say);
            }
            println!("  now: {}", describe(hwnd));
            std::thread::sleep(Duration::from_secs_f64(seconds));
            println!("  changed: {}", compare(&first, &picture(h)));
            let _busy = BUSY.lock().unwrap_or_else(PoisonError::into_inner);
            undo(hwnd);
        }
    }
    std::thread::sleep(Duration::from_millis(700)); // DWM fades
    println!("\nafter:  {}\ndifferent from before: {}", describe(hwnd), compare(&first, &picture(h)));
    Ok(())
}
