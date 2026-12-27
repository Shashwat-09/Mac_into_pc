//! Pictures of windows and of the screen. Physical pixels.
use crate::sys::{self, PhysicalPixels};
use crate::Rect;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HDC, SRCCOPY,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, GetWindowRect, IsHungAppWindow, IsIconic, IsWindowVisible, SetWindowPos, GWL_EXSTYLE, HWND_NOTOPMOST, HWND_TOPMOST,
    PW_RENDERFULLCONTENT, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WS_EX_TOPMOST,
};

/// RGBA, top line first.
#[derive(Debug, Clone, PartialEq)]
pub struct Pixels { pub w: u32, pub h: u32, pub rgba: Vec<u8> }

const LARGEST: i32 = 16384;

impl Pixels {
    /// The part of `r` that lies inside the picture; `r` counts from its top left corner.
    pub fn crop(&self, r: Rect) -> Option<Pixels> {
        let inside = |from: i32, len: i32, all: u32| {
            let end = from.saturating_add(len).clamp(0, all as i32);
            let start = from.clamp(0, end);
            (start as usize, (end - start) as usize)
        };
        let ((x, w), (y, h)) = (inside(r.x, r.w, self.w), inside(r.y, r.h, self.h));
        if w == 0 || h == 0 { return None; }
        let line = self.w as usize * 4;
        let rgba = self.rgba.chunks_exact(line).skip(y).take(h).flat_map(|l| &l[x * 4..(x + w) * 4]).copied().collect();
        Some(Pixels { w: w as u32, h: h as u32, rgba })
    }

    /// Made smaller, never larger, until it fits. Every pixel is the average of all it stands for, so small text stays calm.
    pub fn fit(&self, max_w: u32, max_h: u32) -> Pixels {
        let k = (max_w as f64 / self.w as f64).min(max_h as f64 / self.h as f64);
        if k >= 1.0 { return self.clone(); }
        let size = |n: u32| ((n as f64 * k).round() as u32).max(1);
        let (w, h) = (size(self.w), size(self.h));
        let (across, down) = (shares(self.w, w), shares(self.h, h));
        let line = self.w as usize * 4;
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        let (mut row, mut row_of) = (vec![0f32; w as usize * 3], usize::MAX);
        for (top, parts) in &down {
            let mut sum = vec![0f32; row.len()];
            for (i, share) in parts.iter().enumerate() {
                let y = top + i;
                // Two lines of the result often share a line of the source.
                if row_of != y {
                    narrow(&self.rgba[y * line..(y + 1) * line], &across, &mut row);
                    row_of = y;
                }
                for (s, v) in sum.iter_mut().zip(&row) { *s += v * share; }
            }
            for c in sum.as_chunks::<3>().0 { rgba.extend([c[0].round() as u8, c[1].round() as u8, c[2].round() as u8, 255]); }
        }
        Pixels { w, h, rgba }
    }

    fn all_black(&self) -> bool { self.rgba.as_chunks::<4>().0.iter().all(|p| p[..3] == [0, 0, 0]) }
}

/// For each of `to` pixels: the first of the `from` pixels it covers, and how much each one counts. The shares add up to 1.
fn shares(from: u32, to: u32) -> Vec<(usize, Vec<f32>)> {
    let step = from as f64 / to as f64;
    (0..to)
        .map(|i| {
            let (a, b) = (i as f64 * step, ((i + 1) as f64 * step).min(from as f64));
            let (first, last) = (a.floor() as usize, (b.ceil() as usize).min(from as usize));
            (first, (first..last).map(|p| (((p + 1) as f64).min(b) - (p as f64).max(a)).max(0.0) as f32 / (b - a) as f32).collect())
        })
        .collect()
}

fn narrow(line: &[u8], across: &[(usize, Vec<f32>)], out: &mut [f32]) {
    for ((first, parts), o) in across.iter().zip(out.as_chunks_mut::<3>().0.iter_mut()) {
        o.fill(0.0);
        for (p, share) in line[first * 4..].as_chunks::<4>().0.iter().zip(parts) {
            for (o, v) in o.iter_mut().zip(p) { *o += *v as f32 * share; }
        }
    }
}

/// Lets `draw` paint on a picture of this size and reads it back.
fn painted(w: i32, h: i32, draw: impl FnOnce(HDC) -> bool) -> Option<Pixels> {
    if !(1..=LARGEST).contains(&w) || !(1..=LARGEST).contains(&h) { return None; }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default()
        },
        ..Default::default()
    };
    let bytes = w as usize * h as usize * 4;
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() { return None; }
        let mut bits = core::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0);
        let mut picture = None;
        if let Ok(bitmap) = bitmap {
            let old = SelectObject(dc, bitmap.into());
            if !bits.is_null() && draw(dc) {
                let _ = GdiFlush();
                // SAFETY: the bitmap has 32 bits for each pixel and lives until it is deleted below.
                let mut rgba = core::slice::from_raw_parts(bits as *const u8, bytes).to_vec();
                for p in rgba.as_chunks_mut::<4>().0 {
                    p.swap(0, 2);
                    p[3] = 255;
                }
                picture = Some(Pixels { w: w as u32, h: h as u32, rgba });
            }
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap.into());
        }
        let _ = DeleteDC(dc);
        picture
    }
}

/// A part of the screen as it looks now, in full size.
pub fn screen(area: Rect) -> Option<Pixels> {
    let _px = PhysicalPixels::enter();
    painted(area.w, area.h, |dc| unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() { return false; }
        let done = BitBlt(dc, 0, 0, area.w, area.h, Some(screen), area.x, area.y, SRCCOPY).is_ok();
        ReleaseDC(None, screen);
        done
    })
}

fn size(r: RECT) -> Rect { Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top } }

/// What can be seen of a window, counted from the corner of its whole rectangle, which has an invisible border to resize it.
fn seen(whole: Rect, bounds: Option<Rect>) -> Rect {
    match bounds {
        Some(b) if b.w > 0 && b.h > 0 => Rect { x: b.x - whole.x, y: b.y - whole.y, ..b },
        _ => Rect { x: 0, y: 0, ..whole },
    }
}

/// A window as it looks now, also when others cover it, at most `max_w` wide. None: minimized, hidden, not responding, one of
/// our bars and popups, or protected by its program. Waits for the program that owns the window: not on a thread that must not wait.
pub fn window(hwnd: i64, max_w: u32) -> Option<Pixels> {
    let h = sys::hwnd(hwnd);
    if max_w == 0 || !sys::is_window(h) || (sys::is_ours(sys::window_ids(h).0) && !crate::windows_list::is_app_kind(h)) { return None; }
    if unsafe { !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || IsHungAppWindow(h).as_bool() } { return None; }
    let _px = PhysicalPixels::enter();
    let (mut whole, mut bounds) = (RECT::default(), RECT::default());
    unsafe { GetWindowRect(h, &mut whole) }.ok()?;
    let known = unsafe { DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut bounds).cast(), size_of::<RECT>() as u32) }.is_ok();
    let whole = size(whole);
    let all = painted(whole.w, whole.h, |dc| unsafe { PrintWindow(h, dc, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT)) }.as_bool())?;
    let picture = all.crop(seen(whole, known.then(|| size(bounds))))?;
    (!picture.all_black()).then(|| picture.fit(max_w, u32::MAX))
}

/// The window stays above the others.
pub fn is_top(hwnd: i64) -> bool {
    let h = sys::hwnd(hwnd);
    sys::is_window(h) && unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 != 0
}

/// Keep a window above the others, or no longer. It does not come to the front. False when Windows did not allow it.
pub fn set_top(hwnd: i64, on: bool) -> bool {
    let h = sys::hwnd(hwnd);
    // A window that hangs would make us wait with it.
    if !sys::is_window(h) || unsafe { IsHungAppWindow(h) }.as_bool() { return false; }
    let after = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
    unsafe { SetWindowPos(h, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) }.is_ok() && is_top(hwnd) == on
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// Red counts the columns, green the lines.
    fn sample(w: u32, h: u32) -> Pixels {
        Pixels { w, h, rgba: (0..h).flat_map(|y| (0..w).flat_map(move |x| [x as u8, y as u8, 7, 255])).collect() }
    }
    fn at(p: &Pixels, x: u32, y: u32) -> [u8; 4] { let i = ((y * p.w + x) * 4) as usize; [p.rgba[i], p.rgba[i + 1], p.rgba[i + 2], p.rgba[i + 3]] }
    const fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect { Rect { x, y, w, h } }

    #[test]
    fn a_part_of_a_picture() {
        let p = sample(20, 10).crop(rect(3, 2, 5, 4)).expect("inside");
        assert_eq!((p.w, p.h, p.rgba.len()), (5, 4, 80));
        assert_eq!((at(&p, 0, 0), at(&p, 4, 3)), ([3, 2, 7, 255], [7, 5, 7, 255]));
        let p = sample(20, 10).crop(rect(-5, 8, 100, 100)).expect("cut at the edges");
        assert_eq!((p.w, p.h, at(&p, 0, 0)), (20, 2, [0, 8, 7, 255]));
        for none in [rect(20, 0, 5, 5), rect(0, 0, 0, 5), rect(-9, 0, 5, 5), rect(3, 3, -2, 4), rect(i32::MAX, 0, i32::MAX, 5)] {
            assert_eq!(sample(20, 10).crop(none), None, "{none:?}");
        }
    }

    #[test]
    fn smaller_by_averaging_and_never_larger() {
        let checks = Pixels { w: 8, h: 8, rgba: (0..64).flat_map(|i| if (i % 8 + i / 8) % 2 == 0 { [255, 255, 255, 255] } else { [0, 0, 0, 255] }).collect() };
        let small = checks.fit(4, 100);
        assert_eq!((small.w, small.h), (4, 4));
        assert!(small.rgba.as_chunks::<4>().0.iter().all(|p| *p == [128, 128, 128, 255]), "half white, half black: grey");
        assert_eq!(sample(20, 10).fit(20, 10), sample(20, 10));
        assert_eq!(sample(20, 10).fit(500, 500), sample(20, 10));
        let flat = Pixels { w: 1000, h: 7, rgba: [200, 100, 50, 255].repeat(7000) }.fit(301, 100);
        assert_eq!((flat.w, flat.h), (301, 2));
        assert!(flat.rgba.as_chunks::<4>().0.iter().all(|p| *p == [200, 100, 50, 255]), "one colour stays that colour at any size");
        let tall = sample(10, 200).fit(100, 20);
        assert_eq!((tall.w, tall.h), (1, 20));
    }

    #[test]
    fn the_shares_of_a_pixel_add_up() {
        for (from, to) in [(1920, 520), (7, 3), (5, 5), (1000, 999), (16384, 1)] {
            let all = shares(from, to);
            assert_eq!(all.len(), to as usize);
            for (first, parts) in &all {
                assert!((parts.iter().sum::<f32>() - 1.0).abs() < 1e-3 && first + parts.len() <= from as usize, "{from} to {to}");
            }
        }
    }

    #[test]
    fn the_invisible_border_is_cut_off() {
        assert_eq!(seen(rect(89, 100, 822, 611), Some(rect(100, 100, 800, 600))), rect(11, 0, 800, 600));
        assert_eq!(seen(rect(89, 100, 822, 611), None), rect(0, 0, 822, 611));
        assert_eq!(seen(rect(5, 5, 10, 10), Some(rect(0, 0, 0, 0))), rect(0, 0, 10, 10));
    }

    #[test]
    fn nothing_to_see() {
        assert!(Pixels { w: 2, h: 1, rgba: vec![0, 0, 0, 255, 0, 0, 0, 255] }.all_black());
        assert!(!sample(2, 1).all_black());
        for gone in [0, -1, 0x7fff_fff1] {
            assert_eq!(window(gone, 520), None);
            assert!(!is_top(gone) && !set_top(gone, true) && !set_top(gone, false), "{gone}");
        }
        for bad in [rect(0, 0, 0, 10), rect(0, 0, 10, -1), rect(0, 0, LARGEST + 1, 1)] { assert_eq!(screen(bad), None); }
    }

    /// In memory only. `cargo test -p vt-win real_pictures -- --ignored --nocapture`
    #[test]
    #[ignore = "looks at the real desktop"]
    fn real_pictures() {
        let t = Instant::now();
        let s = screen(rect(0, 0, 200, 100)).expect("the screen");
        println!("screen: {} x {} in {:?}", s.w, s.h, t.elapsed());
        assert_eq!((s.w, s.h, s.rgba.len()), (200, 100, 80_000));
        // The windows of the apps first, then whatever else can be seen: the taskbar and the desktop are windows too.
        let apps = crate::list_windows().into_iter().filter(|w| !w.minimized).map(|w| w.hwnd);
        let others = crate::windows_list::top_level().into_iter().filter(|&h| unsafe { IsWindowVisible(h) }.as_bool()).map(sys::raw);
        let (mut seen, mut asked) = (0, Vec::new());
        for hwnd in apps.chain(others) {
            if seen == 3 { break; }
            if asked.contains(&hwnd) { continue; }
            asked.push(hwnd);
            let t = Instant::now();
            let Some(p) = window(hwnd, 520) else { continue };
            println!("{}: {} x {} in {:?}, on top: {}", sys::class_name(sys::hwnd(hwnd)), p.w, p.h, t.elapsed(), is_top(hwnd));
            assert!(p.w <= 520 && p.rgba.len() == (p.w * p.h * 4) as usize);
            seen += 1;
        }
        assert_eq!(seen, 3);
    }
}
