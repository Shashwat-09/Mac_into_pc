//! For trials. `front bar <hwnd>`: what Windows says about the buttons of a window. `front up`: a small window of ours, made by a
//! program that did not have the last input, asks for the front as the Finder does, and closes after a second.
use windows::core::w;
use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows::Win32::UI::WindowsAndMessaging::*;

/// What lies above a window: class, whether it can be seen, whether it is always on top. No titles.
fn above(h: i64) -> String {
    let mut out = Vec::new();
    let mut at = windows::Win32::Foundation::HWND(h as _);
    for _ in 0..25 {
        let mut b = [0u16; 60];
        let n = unsafe { GetClassNameW(at, &mut b) } as usize;
        let top = unsafe { GetWindowLongPtrW(at, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 != 0;
        out.push(format!("{:x} {}{}{}", at.0 as i64, String::from_utf16_lossy(&b[..n]), if unsafe { IsWindowVisible(at) }.as_bool() { " seen" } else { "" }, if top { " top" } else { "" }));
        match unsafe { GetWindow(at, GW_HWNDPREV) } { Ok(next) => at = next, Err(_) => break }
    }
    out.join(" | ")
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "bar") {
        let h: i64 = args[1].parse().expect("a window");
        println!("{:?}\noverlay {:?}", vt_win::lights::measured(h), vt_win::lights::overlay(h));
        return;
    }
    // The lights on this one window for so many seconds, and what is known about its buttons in every second.
    if args.first().is_some_and(|a| a == "lights") {
        let (h, n): (i64, u32) = (args[1].parse().expect("a window"), args[2].parse().expect("seconds"));
        println!("before {:?}", vt_win::lights::measured(h));
        let lights = vt_win::lights::start(Some(h));
        for i in 1..=n {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let m = vt_win::lights::measured(h);
            println!("{i} {m:?}");
            if m.is_some_and(|m| !m.in_order) {
                println!("  overlay {:x?}, from the window upwards: {}", vt_win::lights::overlay(h), above(h));
            }
        }
        drop(lights);
        vt_win::caps::restore();
        return;
    }
    unsafe {
        let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("Mac_into_pc front trial"), WS_OVERLAPPEDWINDOW, 900, 500, 500, 260, None, None, None, None).expect("window");
        let raw = h.0 as i64;
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        let plain = SetForegroundWindow(h).as_bool() && GetForegroundWindow() == h;
        let ours = vt_win::focus_window(raw);
        println!("plain {plain} ours {ours} front {} keys {}", GetForegroundWindow() == h, GetFocus() == h);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(1);
        let mut m = MSG::default();
        while std::time::Instant::now() < end {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&m); }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let mut above = 0;
        let mut next = GetWindow(h, GW_HWNDPREV);
        while let Ok(o) = next { if IsWindowVisible(o).as_bool() && GetWindowLongPtrW(o, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0 { above += 1; } next = GetWindow(o, GW_HWNDPREV); }
        println!("programs above it: {above}");
        let _ = DestroyWindow(h);
    }
}
