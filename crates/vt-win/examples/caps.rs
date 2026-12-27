//! A title strip on one window that is named by its handle, for a few seconds; no other window is watched or touched.
//! `cargo run -p vt-win --example caps -- <hwnd> [seconds]` (a decimal or 0x number, 10 seconds, at most 15), or
//! `-- restore`: only takes back what an earlier run of any process left behind.
//! While it runs: maximise the window, press the green light, pull it, push it to the upper edge. Each change is printed.
//! At its end and on Ctrl+C the window is put back.
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, Instant};
use vt_win::caps::{self, Measured};
use windows::core::BOOL;
use windows::Win32::System::Console::{SetConsoleCtrlHandler, CTRL_C_EVENT};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};

static STOP: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn on_ctrl_c(what: u32) -> BOOL {
    STOP.store(true, SeqCst); // main() puts the window back
    if what != CTRL_C_EVENT {
        std::thread::sleep(Duration::from_secs(2)); // the console closes: the process ends when this returns
    }
    true.into()
}

fn number(s: &str) -> Option<i64> {
    match s.strip_prefix("0x") {
        Some(hex) => i64::from_str_radix(hex, 16).ok(),
        None => s.parse().ok(),
    }
}

fn say(since: Instant, m: &Measured) {
    let state = match (m.maximised, m.zoomed) {
        (true, _) => "maximised by Windows",
        (_, true) => "large by us",
        _ => "normal",
    };
    println!("{:5.1} s  {state}, moved down {}, corrections {}, marked {}", since.elapsed().as_secs_f32(), m.moved, m.corrections, m.marked);
    println!("         window {:?}\n         seen   {:?} in {:?}", m.window, m.seen, m.work);
    match m.strip {
        Some(s) => println!("         strip  {s:?}, directly behind {}, seam {} px under the app", m.behind, s.y + s.h - m.seen.y),
        None => println!("         no strip"),
    }
    if let Some(c) = m.covered {
        println!("         covers {c:?}: {}", if c.h > 4 { "its buttons" } else { "only the line at its upper edge" });
    }
}

fn main() -> Result<(), String> {
    const HOW: &str = "Give the handle of a window and the seconds, or restore.";
    let args: Vec<String> = std::env::args().skip(1).collect();
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        SetConsoleCtrlHandler(Some(on_ctrl_c), true).map_err(|e| e.to_string())?;
    }
    if args.first().is_some_and(|a| a == "restore") {
        caps::restore();
        return Ok(());
    }
    let hwnd = args.first().and_then(|a| number(a)).ok_or(HOW)?;
    let seconds = args.get(1).map_or(Some(10), |a| a.parse::<u64>().ok()).ok_or(HOW)?.min(15);
    let before = caps::measured(hwnd).ok_or("That window is gone.")?;
    let begin = Instant::now();
    say(begin, &before);
    let lights = vt_win::lights::start_with(Some(hwnd), true)?;
    let mut last = Some(before.clone());
    while begin.elapsed() < Duration::from_secs(seconds) && !STOP.load(SeqCst) {
        std::thread::sleep(Duration::from_millis(50));
        let now = caps::measured(hwnd);
        if now != last {
            match &now {
                Some(m) => say(begin, m),
                None => {
                    println!("The window is gone.");
                    break;
                }
            }
            last = now;
        }
    }
    drop(lights);
    std::thread::sleep(Duration::from_millis(500)); // it was told by a message
    caps::restore();
    if let Some(after) = caps::measured(hwnd) {
        println!("put back:");
        say(begin, &after);
        println!("same place as before: {}, same state: {}", after.window == before.window, after.maximised == before.maximised);
    }
    Ok(())
}
