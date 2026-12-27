//! The window of the wallpaper: a sheet that shows nothing by itself, and on it a child that the chip draws on.
//!
//! Two windows, because another chip needs another child: the new one is shown over the old before that goes. Nothing is ever painted here
//! without the chip: the window of the desktop has no surface of its own since 24H2, and in it Windows shows neither what GDI paints nor
//! what `UpdateLayeredWindow` hands over. The sheet lies in Explorer's window, so its thread never waits for anybody.
use super::Msg;
use image::{imageops, DynamicImage, ImageDecoder, RgbImage};
use std::{cell::{Cell, RefCell}, path::Path, sync::mpsc::{channel, Sender}, time::Duration};
use vt_win::Rect;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::System::{LibraryLoader::GetModuleHandleW, Memory::{HeapOptimizeResources, HeapSetInformation}, SystemServices::HEAP_OPTIMIZE_RESOURCES_INFORMATION};
use windows::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::*;

const CHILD: u32 = WM_APP + 1;
const NO_CHILD: u32 = WM_APP + 2;
const END: u32 = WM_APP + 3;
/// The other thread only passes messages on, so this is long.
const ANSWER: u32 = 3000;

thread_local! {
    static TELL: RefCell<Option<Sender<Msg>>> = const { RefCell::new(None) };
    /// It is just being shown. Windows says "shown" also to a window that was there already.
    static COMES: Cell<bool> = const { Cell::new(false) };
}
fn tell(m: Msg) { TELL.with(|t| if let Some(t) = t.borrow().as_ref() { let _ = t.send(m); }); }

#[derive(Clone, Copy)]
pub struct Sheet(isize);

impl Sheet {
    /// Hidden: `vt_win::desk` shows it.
    pub fn open(at: Rect, to: Sender<Msg>) -> Result<Sheet, String> {
        let (tx, rx) = channel();
        std::thread::Builder::new().name("wallpaper".into()).spawn(move || {
            TELL.with(|t| *t.borrow_mut() = Some(to));
            let made = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); make(at) };
            let there = made.is_ok();
            let _ = tx.send(made.map(|h| Sheet(h.0 as isize)).map_err(|e| format!("the window of the wallpaper did not open: {e}")));
            let mut m = MSG::default();
            while there && unsafe { GetMessageW(&mut m, None, 0, 0) }.0 > 0 { unsafe { DispatchMessageW(&m) }; }
        }).map_err(|e| e.to_string())?;
        rx.recv_timeout(Duration::from_secs(10)).unwrap_or_else(|_| Err("the window of the wallpaper did not open in time".into()))
    }
    pub fn hwnd(self) -> HWND { HWND(self.0 as _) }
    fn ask(self, what: u32, about: isize) -> isize {
        let mut answer = 0;
        unsafe { SendMessageTimeoutW(self.hwnd(), what, WPARAM(0), LPARAM(about), SMTO_ABORTIFHUNG, ANSWER, Some(&mut answer)) };
        answer as isize
    }
    /// A new one for every swap chain. It shows nothing until the first picture comes.
    pub fn child(self) -> Option<HWND> { Some(self.ask(CHILD, 0)).filter(|h| *h != 0).map(|h| HWND(h as _)) }
    pub fn drop_child(self, child: HWND) { self.ask(NO_CHILD, child.0 as isize); }
    pub fn close(self) { let _ = unsafe { PostMessageW(Some(self.hwnd()), END, WPARAM(0), LPARAM(0)) }; }

    pub fn size(self) -> (u32, u32) {
        let mut r = RECT::default();
        let _ = unsafe { GetClientRect(self.hwnd(), &mut r) };
        ((r.right - r.left).max(1) as u32, (r.bottom - r.top).max(1) as u32)
    }
    /// 0: the picture of Windows shows through.
    pub fn alpha(self, a: u8) { let _ = unsafe { SetLayeredWindowAttributes(self.hwnd(), COLORREF(0), a, LWA_ALPHA) }; }
}

/// What the driver and the pictures left behind in the heaps goes back to Windows: some MB after a scene was made.
pub fn trim() {
    let how = HEAP_OPTIMIZE_RESOURCES_INFORMATION { Version: 1, Flags: 0 };
    let _ = unsafe { HeapSetInformation(None, HeapOptimizeResources, Some((&raw const how).cast()), size_of_val(&how)) };
}
fn make(at: Rect) -> windows::core::Result<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        // No brush: what the chip has not drawn yet is see-through, and never black.
        for (name, run) in [(w!("MacIntoPcWallpaper"), hear as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT), (w!("MacIntoPcScene"), quiet)] {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(run), hInstance: instance, lpszClassName: name, ..Default::default() }); // fails when it is there already, which is fine
        }
        let ex = WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_NOPARENTNOTIFY;
        let h = CreateWindowExW(ex, w!("MacIntoPcWallpaper"), w!("Mac_into_pc wallpaper"), WS_POPUP, at.x, at.y, at.w, at.h, None, None, Some(instance), None)?;
        SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA)?;
        Ok(h)
    }
}

unsafe extern "system" fn hear(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                painted(h);
                return LRESULT(0);
            }
            // Nothing is drawn yet when it is shown, so it is see-through until then.
            WM_WINDOWPOSCHANGING if lp.0 != 0 => {
                let p = &*(lp.0 as *const WINDOWPOS);
                if p.flags.contains(SWP_SHOWWINDOW) && GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_VISIBLE.0 == 0 {
                    COMES.set(true);
                    let _ = SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA);
                }
            }
            WM_WINDOWPOSCHANGED if lp.0 != 0 => {
                let p = &*(lp.0 as *const WINDOWPOS);
                if !p.flags.contains(SWP_NOSIZE) {
                    let mut child = GetWindow(h, GW_CHILD).ok();
                    while let Some(c) = child {
                        let _ = SetWindowPos(c, None, 0, 0, p.cx, p.cy, SWP_NOZORDER | SWP_NOACTIVATE);
                        child = GetWindow(c, GW_HWNDNEXT).ok();
                    }
                    tell(Msg::Size);
                }
                if p.flags.contains(SWP_SHOWWINDOW) && COMES.replace(false) { tell(Msg::Shown(true)); }
                if p.flags.contains(SWP_HIDEWINDOW) { tell(Msg::Shown(false)); }
                return LRESULT(0);
            }
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            CHILD => {
                let mut r = RECT::default();
                let _ = GetClientRect(h, &mut r);
                let style = WS_CHILD | WS_VISIBLE | WS_DISABLED | WS_CLIPSIBLINGS;
                let made = CreateWindowExW(WS_EX_NOPARENTNOTIFY, w!("MacIntoPcScene"), None, style, 0, 0, r.right, r.bottom, Some(h), None, None, None);
                if let Ok(c) = made { let _ = SetWindowPos(c, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
                return LRESULT(made.map_or(0, |c| c.0 as isize));
            }
            NO_CHILD => {
                let c = HWND(lp.0 as _);
                if GetParent(c).is_ok_and(|p| p == h) { let _ = DestroyWindow(c); }
                return LRESULT(1);
            }
            END => {
                let _ = DestroyWindow(h);
                return LRESULT(0);
            }
            WM_NCDESTROY => { // ours, or Explorer took it with it
                TELL.with(|t| t.borrow_mut().take());
                PostQuitMessage(0);
            }
            _ => {}
        }
        DefWindowProcW(h, m, wp, lp)
    }
}
/// Nothing is painted. `ValidateRect` would not do: some of these questions have no place, and they would come again for ever.
fn painted(h: HWND) {
    let mut p = PAINTSTRUCT::default();
    unsafe { BeginPaint(h, &mut p); let _ = EndPaint(h, &p); }
}
/// The child: until the chip draws, what lies under it shows.
unsafe extern "system" fn quiet(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => { painted(h); LRESULT(0) }
        _ => unsafe { DefWindowProcW(h, m, wp, lp) },
    }
}

// ---------- pictures ----------
pub fn to_bgra(p: &RgbImage) -> Vec<u8> { p.pixels().flat_map(|p| [p.0[2], p.0[1], p.0[0], 255]).collect() }
pub fn from_bgra(b: &[u8], w: u32, h: u32) -> Option<RgbImage> { RgbImage::from_raw(w, h, b.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect()) }

/// Fills w x h with the picture: as large as it must be, the middle of it.
fn cover(p: &RgbImage, w: u32, h: u32) -> RgbImage {
    let (pw, ph) = (p.width().max(1) as f64, p.height().max(1) as f64);
    let k = (w as f64 / pw).max(h as f64 / ph);
    let part = |of: f64, n: u32| ((n as f64 / k).round().clamp(1.0, of)) as u32;
    let (cw, ch) = (part(pw, w), part(ph, h));
    let cut = imageops::crop_imm(p, (p.width() - cw) / 2, (p.height() - ch) / 2, cw, ch);
    imageops::resize(&*cut, w, h, imageops::FilterType::CatmullRom)
}

/// A picture of the user, for a window of this size. None: neither we nor Windows can read it. Slow: never on a thread that somebody waits for.
pub fn load(path: &Path, (w, h): (u32, u32)) -> Option<RgbImage> {
    let own = || {
        let mut d = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
        let turned = d.orientation().ok(); // photos of a phone lie on their side
        let mut p = DynamicImage::from_decoder(d).ok()?;
        if let Some(t) = turned { p.apply_orientation(t); }
        Some(p)
    };
    let shell = || image::load_from_memory(&vt_files::picture_png(path.to_str()?, w.max(h).min(2560), true)?).ok();
    let p = own().or_else(shell).filter(|p| p.width() > 0 && p.height() > 0)?;
    Some(cover(&flat(p), w, h))
}
/// What is see-through lies on black.
fn flat(p: DynamicImage) -> RgbImage {
    if !p.color().has_alpha() { return p.into_rgb8(); }
    let p = p.into_rgba8();
    RgbImage::from_fn(p.width(), p.height(), |x, y| { let [r, g, b, a] = p.get_pixel(x, y).0; image::Rgb([r, g, b].map(|c| (c as u32 * a as u32 / 255) as u8)) })
}

pub fn jpeg(p: &RgbImage, quality: u8) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode_image(p).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn a_picture_fills_the_window_and_shows_its_middle() {
        let p = RgbImage::from_fn(400, 100, |x, _| if (150..250).contains(&x) { Rgb([200, 100, 50]) } else { Rgb([0, 0, 0]) });
        let c = cover(&p, 50, 50);
        assert_eq!((c.dimensions(), c.get_pixel(25, 25).0, c.get_pixel(1, 1).0), ((50, 50), [200, 100, 50], [200, 100, 50]));
        assert_eq!(cover(&p, 333, 777).dimensions(), (333, 777));
        assert_eq!(cover(&RgbImage::new(1, 1), 1920, 1080).dimensions(), (1920, 1080));
    }

    #[test]
    fn there_and_back() {
        let p = RgbImage::from_fn(5, 3, |x, y| Rgb([x as u8, y as u8, 9]));
        assert_eq!((to_bgra(&p)[..4].to_vec(), from_bgra(&to_bgra(&p), 5, 3)), (vec![9, 0, 0, 255], Some(p)));
    }

    #[test]
    fn a_picture_of_a_phone_stands_upright() {
        let dir = std::env::temp_dir().join(format!("mac_into_pc-test-{}-sheet.png", std::process::id()));
        RgbImage::from_fn(40, 20, |x, _| if x < 20 { Rgb([250, 0, 0]) } else { Rgb([0, 0, 250]) }).save(&dir).unwrap();
        let p = load(&dir, (80, 40)).unwrap();
        assert_eq!((p.dimensions(), p.get_pixel(5, 5).0, p.get_pixel(75, 35).0), ((80, 40), [250, 0, 0], [0, 0, 250]));
        let _ = std::fs::remove_file(&dir);
        assert!(load(&dir, (80, 40)).is_none());
        assert_eq!(flat(DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(1, 1, image::Rgba([200, 100, 0, 128])))).get_pixel(0, 0).0, [100, 50, 0]);
    }
}
