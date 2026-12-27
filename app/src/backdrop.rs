//! What lies behind a popup, as one still picture for its glass (ui/glass.js). Taken just before the popup shows, kept in
//! memory only, replaced at the next opening and dropped when the popup closes. It never leaves this PC or touches a disk.
use crate::state::{lock, AppState};
use serde::Serialize;
use std::sync::{atomic::{AtomicU64, Ordering::SeqCst}, Arc};
use tauri::{AppHandle, Manager};
use vt_win::Rect;
use windows::Win32::Graphics::{Dwm::DwmFlush, Gdi::*};

/// For the page: which picture, and where it lies in css px from the top left corner of the window.
#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
pub struct Glass { pub v: u64, pub x: f64, pub y: f64, pub w: f64, pub h: f64 }

pub struct Shot { v: u64, bmp: Arc<Vec<u8>> }

/// Two physical pixels become one: the glass blurs it anyway.
const SHRINK: i32 = 2;
static NEXT: AtomicU64 = AtomicU64::new(1);

/// `area`: what to look at. `window`: where the popup is going to be. Both physical. None: no picture, the sheet is opaque.
pub fn take(app: &AppHandle, label: &str, area: Rect, window: Rect, scale: f64) -> Option<Glass> {
    let bmp = copy(area)?;
    let v = NEXT.fetch_add(1, SeqCst);
    let st = app.state::<AppState>();
    let mut shots = lock(&st.shots);
    shots.retain(|(l, _)| l != label);
    shots.push((label.to_string(), Shot { v, bmp: Arc::new(bmp) }));
    let css = |n: i32| n as f64 / scale;
    Some(Glass { v, x: css(area.x - window.x), y: css(area.y - window.y), w: css(area.w), h: css(area.h) })
}

pub fn drop_shot(app: &AppHandle, label: &str) { lock(&app.state::<AppState>().shots).retain(|(l, _)| l != label); }

pub fn picture(app: &AppHandle, v: u64) -> Option<Arc<Vec<u8>>> {
    lock(&app.state::<AppState>().shots).iter().find(|(_, s)| s.v == v).map(|(_, s)| s.bmp.clone())
}

/// After hiding a window: wait until the screen shows it gone.
pub fn settle() { for _ in 0..2 { let _ = unsafe { DwmFlush() }; } }

/// A part of the screen as a 24 bit BMP file at half size.
fn copy(a: Rect) -> Option<Vec<u8>> {
    if a.w < SHRINK || a.h < SHRINK || a.w > 16384 || a.h > 16384 { return None; }
    let (w, h) = (a.w / SHRINK, a.h / SHRINK);
    let stride = ((w * 3 + 3) & !3) as usize;
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: h, biPlanes: 1, biBitCount: 24, biCompression: BI_RGB.0,
            biSizeImage: (stride * h as usize) as u32, ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0u8; stride * h as usize];
    let ok = unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() { return None; }
        let dc = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(dc, bitmap.into());
        SetStretchBltMode(dc, HALFTONE);
        let _ = SetBrushOrgEx(dc, 0, 0, None);
        let copied = StretchBlt(dc, 0, 0, w, h, Some(screen), a.x, a.y, a.w, a.h, SRCCOPY).as_bool();
        SelectObject(dc, old);
        let lines = if copied { GetDIBits(dc, bitmap, 0, h as u32, Some(pixels.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS) } else { 0 };
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        lines == h
    };
    ok.then(|| bmp(w, h, &pixels))
}

/// `pixels`: BGR, bottom line first, lines padded to four bytes.
fn bmp(w: i32, h: i32, pixels: &[u8]) -> Vec<u8> {
    let mut f = Vec::with_capacity(54 + pixels.len());
    f.extend_from_slice(b"BM");
    for n in [54 + pixels.len() as u32, 0, 54, 40, w as u32, h as u32] { f.extend_from_slice(&n.to_le_bytes()); }
    for n in [1u16, 24] { f.extend_from_slice(&n.to_le_bytes()); }
    for n in [0u32, pixels.len() as u32, 2835, 2835, 0, 0] { f.extend_from_slice(&n.to_le_bytes()); }
    f.extend_from_slice(pixels);
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bmp_that_a_decoder_reads() {
        let line = |b: u8| [b, 0, 0, 0, 0, b, 0, 0]; // two pixels, padded
        let file = bmp(2, 2, &[line(10), line(20)].concat());
        let img = image::load_from_memory(&file).expect("a picture").to_rgb8();
        assert_eq!(img.dimensions(), (2, 2));
        assert_eq!((img.get_pixel(0, 1).0, img.get_pixel(1, 1).0), ([0, 0, 10], [10, 0, 0]), "the first line is the lowest");
        assert_eq!(img.get_pixel(0, 0).0, [0, 0, 20]);
    }
}
