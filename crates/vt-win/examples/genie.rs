//! One coloured window of our own pours into a point at the bottom centre and back, three times, and is gone after 8 s.
//! `genie`, `genie alpha` and `genie key` try the three ways to make the overlay's ground invisible.
//! Changes no setting of Windows, saves nothing, leaves the windows of other programs alone.
use std::time::Duration;
use vt_win::{genie, Rect};
use windows::core::{w, BOOL};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED};
use windows::Win32::Graphics::Gdi::{BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::*;

unsafe extern "system" fn on_message(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                let mut area = RECT::default();
                let _ = GetClientRect(h, &mut area);
                // A chequered field: every bend and every seam between strips shows.
                let (columns, rows) = (12, 8);
                for i in 0..columns * rows {
                    let (c, r) = (i % columns, i / columns);
                    let level = if (c + r) % 2 == 0 { 235 } else { 120 };
                    let (red, green, blue) = (level * c / columns + 20, level * r / rows + 20, level);
                    let brush = CreateSolidBrush(COLORREF((red | green << 8 | blue << 16) as u32));
                    let x = |c: i32| area.right * c / columns;
                    let y = |r: i32| area.bottom * r / rows;
                    FillRect(dc, &RECT { left: x(c), top: y(r), right: x(c + 1), bottom: y(r + 1) }, brush);
                    let _ = DeleteObject(brush.into());
                }
                let _ = EndPaint(h, &ps);
                LRESULT(0)
            }
            WM_TIMER | WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(h, msg, wp, lp),
        }
    }
}

fn open(screen: Rect) -> windows::core::Result<HWND> {
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(None)?.into();
        let class = w!("GenieExample");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: instance, lpszClassName: class, ..Default::default() });
        let (x, y, wide, high) = (screen.x + screen.w / 8, screen.y + screen.h / 8, screen.w / 2, screen.h / 2);
        // Never takes the focus from what the user is doing.
        let ex = WS_EX_NOACTIVATE | WS_EX_APPWINDOW;
        let h = CreateWindowExW(ex, class, w!("Genie"), WS_OVERLAPPEDWINDOW, x, y, wide, high, None, None, Some(instance), None)?;
        // Without Windows' own animation, for this window alone.
        let off = BOOL(1);
        DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, (&raw const off).cast(), size_of::<BOOL>() as u32)?;
        SetTimer(Some(h), 1, 8000, None);
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        Ok(h)
    }
}

fn main() -> Result<(), String> {
    let ground = match std::env::args().nth(1).as_deref() {
        None => genie::Ground::None,
        Some("alpha") => genie::Ground::Alpha,
        Some("key") => genie::Ground::Key,
        Some(_) => return Err("Usage: genie [alpha | key]".into()),
    };
    let (screen, scale) = vt_win::primary_monitor();
    let window = open(screen).map_err(|e| e.to_string())?;
    let raw = window.0 as i64;

    let size = (48.0 * scale) as i32;
    let icon = Rect { x: screen.x + (screen.w - size) / 2, y: screen.y + screen.h - size - size / 4, w: size, h: size };
    let genie = genie::start(ground, move |h| (h == raw).then_some(icon))?;

    std::thread::scope(|scope| {
        scope.spawn(|| {
            let show = |how| {
                let _ = unsafe { ShowWindowAsync(HWND(raw as _), how) };
            };
            let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
            wait(700);
            for round in 1..=3 {
                show(SW_SHOWMINNOACTIVE);
                let went = genie.pour(raw, genie::Way::In);
                wait(300);
                let came = genie.pour(raw, genie::Way::Out);
                show(SW_SHOWNOACTIVATE);
                println!("round {round}: in {went}, out {came}");
                wait(700);
            }
        });
        let mut msg = MSG::default();
        while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
            unsafe { DispatchMessageW(&msg) };
        }
        genie.stop(); // the overlay goes first, whatever the rounds are doing
    });
    let _ = unsafe { DestroyWindow(window) };
    Ok(())
}
