//! Mission Control's ground with coloured windows of our own: they shrink side by side, stay for 6 s, go back and are gone.
//! `mission 14` makes 14 windows instead of 4 (40 at most). Esc or a click ends it earlier. Prints the times between frames.
//! Changes no setting, leaves the windows of other programs alone: they are only covered meanwhile.
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};
use vt_win::{thumbs::{self, Beat, Event, Item}, Rect};
use windows::core::{w, BOOL};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED};
use windows::Win32::Graphics::Gdi::{BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, GetDC, GetPixel, ReleaseDC, PAINTSTRUCT};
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
                // One colour for each window, in steps: seams between rows and a wrong scale show.
                let hue = GetWindowLongPtrW(h, GWLP_USERDATA) as i32;
                for i in 0..12 {
                    let level = 90 + 12 * i;
                    let (red, green, blue) = match hue % 4 { 0 => (level, 60, 80), 1 => (50, level, 90), 2 => (60, 80, level), _ => (level, level, 60) };
                    let brush = CreateSolidBrush(COLORREF((red | green << 8 | blue << 16) as u32));
                    let y = |i: i32| area.bottom * i / 12;
                    FillRect(dc, &RECT { left: 0, top: y(i), right: area.right, bottom: y(i + 1) }, brush);
                    let _ = DeleteObject(brush.into());
                }
                let _ = EndPaint(h, &ps);
                LRESULT(0)
            }
            _ => DefWindowProcW(h, msg, wp, lp),
        }
    }
}

fn open(screen: Rect, count: i32) -> windows::core::Result<Vec<HWND>> {
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        let class = w!("MissionExample");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: instance, lpszClassName: class, ..Default::default() });
        let mut out = Vec::new();
        for i in 0..count {
            let (wide, high) = (screen.w * (30 + i * 7 % 25) / 100, screen.h * (35 + i * 11 % 25) / 100);
            let (x, y) = (screen.x + (screen.w - wide) * (i * 37 % 100) / 100, screen.y + (screen.h - high) * (10 + i * 53 % 80) / 100);
            let ex = WS_EX_NOACTIVATE | WS_EX_APPWINDOW; // never takes the focus from what the user is doing
            let h = CreateWindowExW(ex, class, w!("Mission"), WS_OVERLAPPEDWINDOW, x, y, wide, high, None, None, Some(instance), None)?;
            SetWindowLongPtrW(h, GWLP_USERDATA, i as isize);
            let off = BOOL(1);
            DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, (&raw const off).cast(), size_of::<BOOL>() as u32)?;
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            out.push(h);
        }
        out.reverse(); // front to back
        Ok(out)
    }
}

/// Our own windows need their messages while we wait. True: ended early.
fn wait(length: Duration, events: &Receiver<Event>, until: impl Fn(Event) -> bool) -> bool {
    let begin = Instant::now();
    while begin.elapsed() < length {
        let mut msg = MSG::default();
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe { DispatchMessageW(&msg) };
        }
        if events.try_recv().is_ok_and(&until) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    false
}

fn print(what: &str, beats: &[Beat]) {
    let ms = |f: fn(&Beat) -> Duration| {
        let all: Vec<f64> = beats.iter().map(|b| f(b).as_secs_f64() * 1000.0).collect();
        (all.iter().sum::<f64>(), all.iter().sum::<f64>() / all.len().max(1) as f64, all.iter().copied().fold(0.0, f64::max))
    };
    let (whole, updates) = (ms(|b| b.whole), ms(|b| b.updates));
    println!("{what}: {} frames in {:.0} ms, {:.1} ms on average, longest {:.1} ms", beats.len(), whole.0, whole.1, whole.2);
    println!("    of that updates {:.1} ms on average, longest {:.1} ms; the rest is waiting for the screen", updates.1, updates.2);
}

/// One scale for all, every row with its own widths and in the middle. Simpler than the page's own layout, but as full.
fn arrange(items: &[Item], screen: Rect, gap: f64) -> Vec<(i64, Rect)> {
    let mut list = items.to_vec();
    list.sort_by_key(|i| i.at.y * 2 + i.at.h);
    let (wide, high) = (screen.w as f64 - 2.0 * gap, screen.h as f64 * 0.72 - gap);
    let sum = |row: &[Item]| row.iter().map(|i| i.at.w as f64).sum::<f64>();
    let tall = |row: &[Item]| row.iter().map(|i| i.at.h).max().unwrap_or(1) as f64;
    let shrink = |per: usize| {
        let across = list.chunks(per).map(|r| (wide - gap * (r.len() - 1) as f64) / sum(r)).fold(1.0, f64::min);
        let rows = list.chunks(per);
        across.min((high - gap * (rows.len() - 1) as f64) / rows.map(tall).sum::<f64>())
    };
    let per = (1..=list.len()).max_by(|&a, &b| shrink(a).total_cmp(&shrink(b))).unwrap_or(1);
    let k = shrink(per).max(0.01);
    println!("{} windows in each row, all at {k:.2} of their size", per);
    let mut y = screen.y as f64 + screen.h as f64 * 0.17;
    let mut out = Vec::new();
    for row in list.chunks_mut(per) {
        row.sort_by_key(|i| i.at.x * 2 + i.at.w);
        let mut x = screen.x as f64 + (screen.w as f64 - sum(row) * k - gap * (row.len() - 1) as f64) / 2.0;
        for i in row.iter() {
            let (w, h) = (i.at.w as f64 * k, i.at.h as f64 * k);
            out.push((i.hwnd, Rect { x: x as i32, y: (y + (tall(row) * k - h) / 2.0) as i32, w: w as i32, h: h as i32 }));
            x += w + gap;
        }
        y += tall(row) * k + gap;
    }
    out
}

fn main() -> Result<(), String> {
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let count = std::env::args().nth(1).and_then(|a| a.parse::<i32>().ok()).unwrap_or(4).clamp(1, 40);
    let (screen, scale) = vt_win::primary_monitor();
    let windows = open(screen, count).map_err(|e| e.to_string())?;
    let (tx, events) = channel();
    let stage = thumbs::stage(move |e| { let _ = tx.send(e); })?;
    wait(Duration::from_millis(700), &events, |_| false);

    let items: Vec<Item> = windows.iter().filter_map(|h| Some(Item { hwnd: h.0 as i64, at: thumbs::frame(h.0 as i64)? })).collect();
    println!("{} windows, scale {scale}", items.len());
    stage.show(items.clone(), screen, scale, 0);
    wait(Duration::from_millis(400), &events, |_| false); // looks like the desktop, with the other windows gone

    let mut slots = arrange(&items, screen, 28.0 * scale);
    let small = Rect { x: screen.x + screen.w * 45 / 100, y: screen.y + screen.h * 4 / 100, w: screen.w / 10, h: screen.h / 10 };
    slots.push((thumbs::DESKTOP, small));
    stage.place(slots);
    let early = wait(Duration::from_secs(3), &events, |e| e == Event::Esc);
    print("in", &stage.beats());
    let (moving, resting) = stage.pictures();
    println!("pictures: {moving} updated in every frame, {resting} more at rest for the round corners");

    unsafe {
        let dc = GetDC(None);
        let at = |x: i32, y: i32| { let c = GetPixel(dc, x, y).0; format!("#{:02x}{:02x}{:02x}", c & 255, c >> 8 & 255, c >> 16 & 255) };
        println!("ground at three places: {} {} {}", at(screen.x + 6, screen.y + screen.h / 2), at(screen.x + 6, screen.y + 6), at(screen.x + screen.w - 6, screen.y + screen.h / 2));
        println!("small desktop: {} (all #000000: Windows gives no picture of the desktop)", at(small.x + small.w / 2, small.y + small.h / 2));
        ReleaseDC(None, dc);
    }
    if !early {
        wait(Duration::from_secs(3), &events, |e| e == Event::Esc);
    }
    stage.back(None);
    let back = wait(Duration::from_secs(1), &events, |e| e == Event::Back);
    print("out", &stage.beats());
    println!("the stage hid itself: {back}");
    drop(stage);
    for h in windows {
        let _ = unsafe { DestroyWindow(h) };
    }
    Ok(())
}
