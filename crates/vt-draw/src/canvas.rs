//! What a face draws on. All numbers are css px; inside everything is turned into pixels of the screen before Direct2D sees it.
use crate::kept::Kept;
use crate::path::{self, Step};
use crate::text::{self, Line};
use crate::{screen, shade, Align, Colour, Cut, Font, Image, R};
use std::cell::{Cell, RefCell};
use std::mem::ManuallyDrop;
use std::rc::Rc;
use std::sync::Arc;
use windows::core::{implement, s, w, Interface, Result, GUID};
use windows::Win32::Foundation::{D2DERR_RECREATE_TARGET, RECT};
use windows::Win32::Graphics::Direct2D::{Common::*, *};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::{GUID_WICPixelFormat32bppPBGRA, IWICBitmapLock, IWICBitmapLock_Impl};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_numerics::{Matrix3x2, Vector2};

// ---------- what every thread has once ----------

/// Direct2D by the processor, and what was made with it. One for each thread that draws.
pub struct Kit { f: ID2D1Factory, target: RefCell<Option<Target>>, made: RefCell<Made>,
    /// For which colours of the screen (`screen::turn`) the pictures were made.
    turn: Cell<u32> }
#[derive(Clone)]
struct Target { rt: ID2D1DCRenderTarget, ink: ID2D1SolidColorBrush }
/// Bound to the target: gone when it is lost.
struct Made {
    pics: Kept<(u64, u8, u32, u32), ID2D1Bitmap>,
    masks: Kept<Shadow, Rc<(shade::Shade, ID2D1Bitmap)>>,
    lines: Kept<LineKey, Rc<Option<Drawn>>>,
    shapes: Kept<Said, Rc<Line>>,
    paths: Kept<String, ID2D1PathGeometry>,
}
/// What, in which size, weight and spacing, and as which kind (tabular, thin).
type Said = (String, [u32; 3], u8);
/// What, how far behind a whole pixel it begins (and whether in the colours of the screen), red, green, blue, and how soft (eighths of a pixel).
type LineKey = (Said, u8, u32, u16);
/// Width and height in pixels, radius, sigma, dy, spread in eighths of a pixel, and the colour.
type Shadow = [i32; 7];
/// A line in its colour: where it lies from the start of the line on its base line.
struct Drawn { x: i32, y: i32, w: u32, h: u32, bits: ID2D1Bitmap }

/// Limits in bytes, for each thread that draws.
const PICS: usize = 6 << 20;
const MASKS: usize = 1 << 20;
const LINES: usize = 3 << 18;
const SHAPES: usize = 3 << 16;
const PATHS: usize = 1 << 18;

thread_local! { static KIT: RefCell<Held> = const { RefCell::new(Held(None)) }; }
/// A thread that ends gives its kit back. The main thread ends with the whole program: then Direct2D and DirectWrite are gone already, and the kit is
/// left to Windows.
struct Held(Option<Rc<Kit>>);
impl Drop for Held { fn drop(&mut self) { if program_ends() { std::mem::forget(self.0.take()); } } }
/// `RtlDllShutdownInProgress`: looked up while all is well, since at the end nothing may be loaded any more.
fn program_ends() -> bool {
    static ASK: std::sync::OnceLock<Option<unsafe extern "system" fn() -> u8>> = std::sync::OnceLock::new();
    let ask = ASK.get_or_init(|| unsafe {
        let f = GetProcAddress(GetModuleHandleW(w!("ntdll.dll")).ok()?, s!("RtlDllShutdownInProgress"))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn() -> u8>(f))
    });
    // Not to be found: better to leave a little memory than to end with a fault.
    ask.is_none_or(|f| unsafe { f() } != 0)
}
impl Kit {
    pub fn here() -> Result<Rc<Kit>> {
        KIT.with(|k| {
            if let Some(k) = &k.borrow().0 { return Ok(k.clone()); }
            program_ends();
            let f: ID2D1Factory = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
            let made = Made { pics: Kept::new(PICS), masks: Kept::new(MASKS), lines: Kept::new(LINES), shapes: Kept::new(SHAPES), paths: Kept::new(PATHS) };
            let kit = Rc::new(Kit { f, target: RefCell::new(None), made: RefCell::new(made), turn: Cell::new(0) });
            k.borrow_mut().0 = Some(kit.clone());
            Ok(kit)
        })
    }
    /// Before a thread ends: not left to the moment when Windows takes it down.
    pub fn forget() { let k = KIT.with(|k| k.borrow_mut().0.take()); drop(k); }
    fn target(&self) -> Result<Target> {
        if let Some(t) = &*self.target.borrow() { return Ok(t.clone()); }
        let p = D2D1_RENDER_TARGET_PROPERTIES { r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE, pixelFormat: format(DXGI_FORMAT_B8G8R8A8_UNORM), dpiX: 96., dpiY: 96., ..Default::default() };
        let t = unsafe {
            let rt = self.f.CreateDCRenderTarget(&p)?;
            Target { ink: rt.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?, rt }
        };
        *self.target.borrow_mut() = Some(t.clone());
        Ok(t)
    }
    /// Gives back the target and all pictures made for it. They are made again when needed.
    pub fn drop_target(&self) {
        *self.target.borrow_mut() = None;
        let mut m = self.made.borrow_mut();
        m.pics.clear(); m.masks.clear(); m.lines.clear();
    }
    /// Draws into the part `d` of `s`; the rest of `s` is not touched. The part is transparent before.
    /// `shown`: for a window, so in the colours of the screen; else in sRGB.
    pub fn paint<T>(self: &Rc<Self>, s: &Surface, d: RECT, scale: f32, shown: bool, f: impl FnOnce(&mut Canvas) -> T) -> Result<T> {
        let t = self.target()?;
        let turn = screen::turn();
        if self.turn.replace(turn) != turn { let mut m = self.made.borrow_mut(); m.pics.clear(); m.masks.clear(); m.lines.clear(); }
        let tones = if shown { screen::now() } else { None };
        let part = R { x: d.left as f32 / scale, y: d.top as f32 / scale, w: (d.right - d.left) as f32 / scale, h: (d.bottom - d.top) as f32 / scale };
        unsafe {
            t.rt.BindDC(s.dc, &d)?;
            t.rt.BeginDraw();
            t.rt.SetTransform(&Matrix3x2::identity());
            t.rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            t.rt.Clear(None);
        }
        let at = State { k: scale, x: -d.left as f32, y: -d.top as f32, alpha: 1., crisp: false, raw: false, open: 0 };
        let mut c = Canvas { kit: self.clone(), t, tones, scale, part, at, stack: vec![], open: vec![] };
        // The end has to be told to Direct2D also when the face panics: `Canvas` does it when it is dropped.
        let out = f(&mut c);
        let end = c.end();
        if let Err(e) = &end { if e.code() == D2DERR_RECREATE_TARGET { self.drop_target(); } }
        end.map(|_| out)
    }
}
fn format(f: DXGI_FORMAT) -> D2D1_PIXEL_FORMAT { D2D1_PIXEL_FORMAT { format: f, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED } }

/// A sheet of pixels that GDI and Direct2D can draw on. Windows gives memory only to those parts of it that are really used.
pub struct Surface { pub dc: HDC, bm: HBITMAP, old: HGDIOBJ, bits: *mut u8, pub w: i32, pub h: i32 }
#[cfg(test)]
thread_local! {
    /// For tests, on the thread of a window: so many more sheets cannot be made. Those of one pixel can, unless the second is true.
    pub static SHORT: Cell<(u32, bool)> = const { Cell::new((0, false)) };
}
impl Surface {
    pub fn new(w: i32, h: i32) -> Result<Surface> { unsafe {
        #[cfg(test)]
        { let (n, all) = SHORT.get(); if n > 0 && (all || w * h > 1) { SHORT.set((n - u32::from(n != u32::MAX && w * h > 1), all)); return Err(windows::Win32::Foundation::E_OUTOFMEMORY.into()); } }
        let dc = CreateCompatibleDC(None);
        let b = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        match CreateDIBSection(None, &b, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(bm) => Ok(Surface { dc, old: SelectObject(dc, bm.into()), bm, bits: bits as _, w, h }),
            Err(e) => { let _ = DeleteDC(dc); Err(e) }
        }
    } }
    pub fn image(&self) -> Image {
        unsafe { let _ = GdiFlush(); }
        let b = unsafe { std::slice::from_raw_parts(self.bits, (self.w * self.h * 4) as usize) };
        Image::from_bgra(self.w as u32, self.h as u32, b.to_vec())
    }
}
impl Drop for Surface { fn drop(&mut self) { unsafe { SelectObject(self.dc, self.old); let _ = DeleteObject(self.bm.into()); let _ = DeleteDC(self.dc); } } }

/// A thread that drew pictures and will draw no more gives back what it kept for them.
pub fn forget() { Kit::forget(); }
/// Draws without a window. The picture is in sRGB, whatever the screen is: drawn into a window it gets the colours of the screen like any other.
pub fn render(w: f32, h: f32, scale: f32, f: impl FnOnce(&mut Canvas)) -> Image { picture(w, h, scale, false, f) }
/// The same as a window shows it: in the colours of the screen (`screen`).
pub fn render_shown(w: f32, h: f32, scale: f32, f: impl FnOnce(&mut Canvas)) -> Image { picture(w, h, scale, true, f).of_screen() }
fn picture(w: f32, h: f32, scale: f32, shown: bool, f: impl FnOnce(&mut Canvas)) -> Image {
    let n = |v: f32| (v * scale).round().clamp(1., 16384.) as i32;
    let (w, h) = (n(w), n(h));
    let made = || -> Result<Image> {
        let (kit, s) = (Kit::here()?, Surface::new(w, h)?);
        kit.paint(&s, RECT { left: 0, top: 0, right: w, bottom: h }, scale, shown, f)?;
        Ok(s.image())
    };
    made().unwrap_or_else(|e| { crate::window::fault(&format!("a picture could not be drawn: {e}")); Image::from_bgra(w as u32, h as u32, vec![]) })
}

/// Pixels of ours that Direct2D may read where they are. It asks for them through this interface of the Windows Imaging Component.
#[implement(IWICBitmapLock)]
struct Lent(Pixels);
enum Pixels { Own(u32, u32, Vec<u8>), Of(Image) }
unsafe fn tell<T>(to: *mut T, v: T) { if !to.is_null() { *to = v; } }
impl Pixels {
    fn size(&self) -> (u32, u32) { match self { Pixels::Own(w, h, _) => (*w, *h), Pixels::Of(i) => (i.w(), i.h()) } }
    fn bits(&self) -> &[u8] { match self { Pixels::Own(.., b) => b, Pixels::Of(i) => i.bits() } }
}
#[allow(non_snake_case)]
impl IWICBitmapLock_Impl for Lent_Impl {
    fn GetSize(&self, w: *mut u32, h: *mut u32) -> Result<()> { let s = self.0.size(); unsafe { tell(w, s.0); tell(h, s.1); } Ok(()) }
    fn GetStride(&self) -> Result<u32> { Ok(self.0.size().0 * 4) }
    fn GetDataPointer(&self, n: *mut u32, bits: *mut *mut u8) -> Result<()> { let b = self.0.bits(); unsafe { tell(n, b.len() as u32); tell(bits, b.as_ptr() as *mut u8); } Ok(()) }
    fn GetPixelFormat(&self) -> Result<GUID> { Ok(GUID_WICPixelFormat32bppPBGRA) }
}

// ---------- the canvas ----------

/// `opacity`, `translate`, `zoom`, `clip`, `crisp` and `fade` hold until the `restore` that belongs to the last `save`.
pub struct Canvas { kit: Rc<Kit>, t: Target, tones: Option<Arc<screen::Table>>, scale: f32, part: R, at: State, stack: Vec<State>, open: Vec<Open> }
/// pixel = css px * k + x
#[derive(Clone, Copy)]
struct State { k: f32, x: f32, y: f32, alpha: f32, crisp: bool, raw: bool, open: usize }
enum Open { Clip, Layer }

/// In pixels of the screen, from the corner of the part that is drawn.
#[derive(Clone, Copy)]
struct Px { l: f32, t: f32, r: f32, b: f32 }
impl Px {
    fn d2d(&self) -> D2D_RECT_F { D2D_RECT_F { left: self.l, top: self.t, right: self.r, bottom: self.b } }
    fn w(&self) -> f32 { self.r - self.l }
    fn h(&self) -> f32 { self.b - self.t }
    fn inset(&self, d: f32) -> Px { Px { l: self.l + d, t: self.t + d, r: self.r - d, b: self.b - d } }
    fn whole(&self) -> Px { Px { l: near(self.l), t: near(self.t), r: near(self.r), b: near(self.b) } }
}
/// To the nearest whole number, a half upwards: as Chromium does it with edges.
fn near(v: f32) -> f32 { (v + 0.5).floor() }
/// Red, green, blue in one number: the colour of things that are made in their colour.
fn dye(c: Colour) -> u32 { let e = |v: f32| (v.clamp(0., 1.) * 255.).round() as u32; e(c.r) << 16 | e(c.g) << 8 | e(c.b) }
/// A mask in its colour. Direct2D could lay down the mask itself, but up to a tenth of a pixel beside its place, slowly, and it keeps memory each time.
fn dyed(grey: &[u8], c: u32) -> Vec<u8> {
    let of = |a: u8, v: u32| (((v & 255) * a as u32 + 127) / 255) as u8;
    grey.iter().flat_map(|&a| [of(a, c), of(a, c >> 8), of(a, c >> 16), a]).collect()
}
/// A line as its own shadow.
fn softened(m: text::Drawn, sigma: f32, dye: u32) -> text::Drawn {
    if sigma <= 0. { return m; }
    let rim = (sigma * 3.).ceil() as usize;
    let (w, h) = (m.w as usize + 2 * rim, m.h as usize + 2 * rim);
    let mut a = vec![0u8; w * h];
    for (y, row) in m.bits.chunks_exact(m.w as usize * 4).enumerate() { for (x, p) in row.as_chunks::<4>().0.iter().enumerate() { a[(y + rim) * w + x + rim] = p[3]; } }
    shade::blur(&mut a, w, h, 1, sigma, false);
    text::Drawn { x: m.x - rim as i32, y: m.y - rim as i32, w: w as u32, h: h as u32, bits: dyed(&a, dye) }
}
const fn v2(x: f32, y: f32) -> Vector2 { Vector2 { X: x, Y: y } }
fn colour(c: Colour, alpha: f32) -> D2D1_COLOR_F { D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a * alpha } }

impl Canvas {
    pub fn scale(&self) -> f32 { self.scale }
    /// The part of the window that is drawn now. What lies outside need not be drawn.
    pub fn part(&self) -> R { self.part }
    /// Whether anything of `r` can be seen in the part that is drawn now.
    pub fn sees(&self, r: R) -> bool {
        let (p, w, h) = (self.px(r), self.part.w * self.scale, self.part.h * self.scale);
        p.l < w && p.t < h && p.r > 0. && p.b > 0.
    }
    /// The same place with its edges on whole pixels of the screen, as the browser does it with every box that stands still.
    pub fn snap(&self, r: R) -> R {
        let (p, s) = (self.px(r).whole(), &self.at);
        R { x: (p.l - s.x) / s.k, y: (p.t - s.y) / s.k, w: p.w() / s.k, h: p.h() / s.k }
    }
    /// The colours that follow were measured on the screen (that of a window, for example) and are drawn as they are, until `restore`. Pictures say it
    /// themselves: `Image::of_screen`.
    pub fn of_screen(&mut self, on: bool) { self.at.raw = on; }
    /// A colour as the screen wants it.
    fn shown(&self, c: Colour) -> Colour { match &self.tones { Some(t) if !self.at.raw => t.colour(c), _ => c } }
    fn dye(&self, c: Colour) -> u32 { dye(self.shown(c)) }
    /// From now on every box snaps by itself.
    pub fn crisp(&mut self, on: bool) { self.at.crisp = on; }

    fn px(&self, r: R) -> Px { let s = &self.at; Px { l: r.x * s.k + s.x, t: r.y * s.k + s.y, r: (r.x + r.w) * s.k + s.x, b: (r.y + r.h) * s.k + s.y } }
    /// For boxes: on whole pixels where that was asked.
    fn boxed(&self, r: R) -> Px { let p = self.px(r); if self.at.crisp { p.whole() } else { p } }
    fn ink(&self, c: Colour) -> Option<&ID2D1SolidColorBrush> {
        let c = colour(self.shown(c), self.at.alpha);
        if c.a <= 0. { return None; }
        unsafe { self.t.ink.SetColor(&c); }
        Some(&self.t.ink)
    }

    // ---------- boxes and lines ----------

    /// Fully transparent: the mouse goes through.
    pub fn clear(&mut self, r: R) {
        let p = self.px(r).whole();
        unsafe { self.t.rt.PushAxisAlignedClip(&p.d2d(), D2D1_ANTIALIAS_MODE_ALIASED); self.t.rt.Clear(None); self.t.rt.PopAxisAlignedClip(); }
    }
    pub fn fill(&mut self, r: R, radius: f32, c: Colour) {
        let p = self.boxed(r);
        if let Some(b) = self.ink(c) { self.fill_px(p, radius * self.at.k, b); }
    }
    fn fill_px(&self, p: Px, radius: f32, b: impl windows::core::Param<ID2D1Brush>) {
        if p.w() <= 0. || p.h() <= 0. { return; }
        let r = radius.min(p.w() / 2.).min(p.h() / 2.);
        unsafe {
            if r <= 0. { self.t.rt.FillRectangle(&p.d2d(), b) } else { self.t.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: p.d2d(), radiusX: r, radiusY: r }, b) }
        }
    }
    /// The continuous corner of a Mac.
    pub fn fill_mac(&mut self, r: R, radius: f32, c: Colour) {
        let p = self.boxed(r);
        let Some(g) = self.mac_px(p, radius * self.at.k) else { return };
        if let Some(b) = self.ink(c) { unsafe { self.t.rt.FillGeometry(&g, b, None) } }
    }
    fn mac_px(&self, p: Px, radius: f32) -> Option<ID2D1PathGeometry> {
        if p.w() <= 0. || p.h() <= 0. { return None; }
        self.geometry(&path::mac(p.l, p.t, p.w(), p.h(), radius)).ok()
    }
    /// A line inside the edge, as `box-shadow: inset 0 0 0 <width>`.
    pub fn stroke(&mut self, r: R, radius: f32, width: f32, c: Colour) {
        let (p, w) = (self.boxed(r), width * self.at.k);
        let (q, rr) = (p.inset(w / 2.), (radius * self.at.k).min(p.w() / 2.).min(p.h() / 2.) - w / 2.);
        if q.w() <= 0. || q.h() <= 0. { return; }
        let Some(b) = self.ink(c) else { return };
        unsafe {
            if rr <= 0. { self.t.rt.DrawRectangle(&q.d2d(), b, w, None) } else { self.t.rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: q.d2d(), radiusX: rr, radiusY: rr }, b, w, None) }
        }
    }
    /// A line around the outside of the edge, as `box-shadow: 0 0 0 <width>`.
    pub fn stroke_out(&mut self, r: R, radius: f32, width: f32, c: Colour) {
        let (p, w) = (self.boxed(r), width * self.at.k);
        let (q, rr) = (p.inset(-w / 2.), (radius * self.at.k).min(p.w() / 2.).min(p.h() / 2.) + w / 2.);
        let Some(b) = self.ink(c) else { return };
        unsafe { self.t.rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: q.d2d(), radiusX: rr, radiusY: rr }, b, w, None) }
    }
    /// The same as `stroke` along the continuous corner.
    pub fn stroke_mac(&mut self, r: R, radius: f32, width: f32, c: Colour) {
        let (p, w) = (self.boxed(r), width * self.at.k);
        let Some(g) = self.mac_px(p.inset(w / 2.), radius * self.at.k - w / 2.) else { return };
        if let Some(b) = self.ink(c) { unsafe { self.t.rt.DrawGeometry(&g, b, w, None) } }
    }
    /// With flat ends.
    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, c: Colour) {
        let (a, z) = (self.px(R::new(x1, y1, 0., 0.)), self.px(R::new(x2, y2, 0., 0.)));
        if let Some(b) = self.ink(c) { unsafe { self.t.rt.DrawLine(v2(a.l, a.t), v2(z.l, z.t), b, width * self.at.k, None) } }
    }
    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, c: Colour) {
        let (p, r) = (self.px(R::new(cx, cy, 0., 0.)), r * self.at.k);
        if let Some(b) = self.ink(c) { unsafe { self.t.rt.FillEllipse(&D2D1_ELLIPSE { point: v2(p.l, p.t), radiusX: r, radiusY: r }, b) } }
    }
    /// A piece of a ring, clockwise from the top; `from` and `to` in turns (0 to 1). `r` is the outer edge. The ends are flat.
    #[allow(clippy::too_many_arguments)]
    pub fn ring(&mut self, cx: f32, cy: f32, r: f32, width: f32, from: f32, to: f32, c: Colour) { self.arc(cx, cy, r, width, from, to, false, c); }
    /// The same with round ends, which reach out by half of the width.
    #[allow(clippy::too_many_arguments)]
    pub fn ring_round(&mut self, cx: f32, cy: f32, r: f32, width: f32, from: f32, to: f32, c: Colour) { self.arc(cx, cy, r, width, from, to, true, c); }
    #[allow(clippy::too_many_arguments)]
    fn arc(&mut self, cx: f32, cy: f32, r: f32, width: f32, from: f32, to: f32, round: bool, c: Colour) {
        let (p, k) = (self.px(R::new(cx, cy, 0., 0.)), self.at.k);
        let (w, r, long) = (width * k, (r - width / 2.) * k, to - from);
        if r <= 0. || long <= 0. { return; }
        let Some(b) = self.ink(c) else { return };
        if long >= 0.99999 { unsafe { self.t.rt.DrawEllipse(&D2D1_ELLIPSE { point: v2(p.l, p.t), radiusX: r, radiusY: r }, b, w, None) } return; }
        let at = |turn: f32| { let a = turn * std::f32::consts::TAU; (p.l + r * a.sin(), p.t - r * a.cos()) };
        let steps = [Step::Move(at(from)), Step::Arc { rx: r, ry: r, turn: 0., large: long > 0.5, clockwise: true, to: at(to) }];
        let Ok(g) = self.geometry(&steps) else { return };
        let ends = if round { self.round_ends().ok() } else { None };
        unsafe { self.t.rt.DrawGeometry(&g, b, w, ends.as_ref()) }
    }
    fn round_ends(&self) -> Result<ID2D1StrokeStyle> {
        let p = D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 10., ..Default::default() };
        unsafe { self.kit.f.CreateStrokeStyle(&p, None) }
    }

    // ---------- colours that change ----------

    /// `linear-gradient(<angle>deg, …)`: 180 is from the top to the bottom, 90 from the left to the right. Stops 0 to 1.
    pub fn gradient(&mut self, r: R, radius: f32, angle: f32, stops: &[(f32, Colour)]) {
        let p = self.boxed(r);
        if let Some(b) = self.angled(p, angle, stops) { self.fill_px(p, radius * self.at.k, &b); }
    }
    pub fn gradient_mac(&mut self, r: R, radius: f32, angle: f32, stops: &[(f32, Colour)]) {
        let p = self.boxed(r);
        let (Some(b), Some(g)) = (self.angled(p, angle, stops), self.mac_px(p, radius * self.at.k)) else { return };
        unsafe { self.t.rt.FillGeometry(&g, &b, None) }
    }
    fn angled(&self, p: Px, angle: f32, stops: &[(f32, Colour)]) -> Option<ID2D1LinearGradientBrush> {
        let (s, c) = angle.to_radians().sin_cos();
        let half = ((p.w() * s).abs() + (p.h() * c).abs()) / 2.;
        let (mx, my) = ((p.l + p.r) / 2., (p.t + p.b) / 2.);
        self.linear((mx - s * half, my + c * half), (mx + s * half, my - c * half), stops)
    }
    fn linear(&self, a: (f32, f32), z: (f32, f32), stops: &[(f32, Colour)]) -> Option<ID2D1LinearGradientBrush> {
        let all = self.stops(stops)?;
        unsafe { self.t.rt.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v2(a.0, a.1), endPoint: v2(z.0, z.1) }, None, &all) }.ok()
    }
    /// `radial-gradient(<rx>px <ry>px at <cx>px <cy>px, …)` in a box.
    #[allow(clippy::too_many_arguments)]
    pub fn glow(&mut self, r: R, radius: f32, cx: f32, cy: f32, rx: f32, ry: f32, stops: &[(f32, Colour)]) {
        let (p, m, k) = (self.boxed(r), self.px(R::new(cx, cy, 0., 0.)), self.at.k);
        let Some(all) = self.stops(stops) else { return };
        let b = unsafe { self.t.rt.CreateRadialGradientBrush(&D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: v2(m.l, m.t), gradientOriginOffset: v2(0., 0.), radiusX: rx * k, radiusY: ry * k }, None, &all) };
        if let Ok(b) = b { self.fill_px(p, radius * k, &b); }
    }
    /// The browser mixes multiplied colours, Direct2D plain ones. Where the alpha changes, steps between the stops say what the browser would show.
    fn stops(&self, stops: &[(f32, Colour)]) -> Option<ID2D1GradientStopCollection> {
        let mut all: Vec<D2D1_GRADIENT_STOP> = vec![];
        for (i, &(at, c)) in stops.iter().enumerate() {
            if let Some(&(was, b)) = i.checked_sub(1).and_then(|j| stops.get(j)) {
                if (b.a - c.a).abs() > 0.01 && (b.r, b.g, b.b) != (c.r, c.g, c.b) {
                    for s in 1..16 { let t = s as f32 / 16.; all.push(D2D1_GRADIENT_STOP { position: was + (at - was) * t, color: colour(self.shown(b.mix(c, t)), self.at.alpha) }); }
                }
            }
            all.push(D2D1_GRADIENT_STOP { position: at, color: colour(self.shown(c), self.at.alpha) });
        }
        if all.is_empty() { return None; }
        unsafe { self.t.rt.CreateGradientStopCollection(&all, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) }.ok()
    }

    // ---------- shadows ----------

    /// `box-shadow: 0 <dy>px <blur>px`: only outside of the box, as in css.
    pub fn shadow(&mut self, r: R, radius: f32, blur: f32, dy: f32, c: Colour) { self.shadow_spread(r, radius, blur, dy, 0., c); }
    /// `box-shadow: 0 <dy>px <blur>px <spread>px`
    #[allow(clippy::too_many_arguments)]
    pub fn shadow_spread(&mut self, r: R, radius: f32, blur: f32, dy: f32, spread: f32, c: Colour) {
        let (p, k) = (self.px(r).whole(), self.at.k);
        if p.w() < 1. || p.h() < 1. || c.a <= 0. { return; }
        let e = |v: f32| (v * k * 8.).round() as i32;
        let (sigma, rad) = (e(blur / 2.), e(radius).min((p.w().min(p.h()) * 4.) as i32));
        // From this size on only the length of the edges is different, and those are drawn as long as needed.
        let far = 4 * ((sigma as f32 * 3. / 8. + (rad as f32 + e(dy).abs() as f32) / 8. + e(spread).max(0) as f32 / 8.).ceil() as i32 + 4);
        let key = [(p.w() as i32).min(far), (p.h() as i32).min(far), rad, sigma, e(dy), e(spread), self.dye(c) as i32];
        let kept = self.kit.made.borrow_mut().masks.get(&key);
        let made = kept.or_else(|| {
            let f = |i: usize| key[i] as f32 / 8.;
            let s = shade::shade(key[0] as u32, key[1] as u32, f(2), f(3), f(4), f(5));
            let b = self.bitmap(Pixels::Own(s.w, s.h, dyed(&s.bits, self.dye(c))))?;
            let n = s.bits.len() * 4;
            let s = Rc::new((shade::Shade { bits: vec![], ..s }, b));
            self.kit.made.borrow_mut().masks.put(key, s.clone(), n);
            Some(s)
        });
        let Some(m) = made else { return };
        let (s, b) = &*m;
        let o = s.out as f32;
        // Nine pieces: where they begin and end, in the picture and on the screen.
        let (sx, sy) = ([0., s.cx as f32, (s.w - s.cx) as f32, s.w as f32], [0., s.cy as f32, (s.h - s.cy) as f32, s.h as f32]);
        let (l, t, rr, bb) = (p.l - o, p.t - o, p.r + o, p.b + o);
        let (dx, dy) = ([l, l + s.cx as f32, rr - s.cx as f32, rr], [t, t + s.cy as f32, bb - s.cy as f32, bb]);
        for y in 0..3 { for x in 0..3 {
            let (from, to) = (Px { l: sx[x], t: sy[y], r: sx[x + 1], b: sy[y + 1] }, Px { l: dx[x], t: dy[y], r: dx[x + 1], b: dy[y + 1] });
            if from.w() <= 0. || from.h() <= 0. || to.w() <= 0. || to.h() <= 0. { continue; }
            unsafe { self.t.rt.DrawBitmap(b, Some(&to.d2d()), c.a * self.at.alpha, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, Some(&from.d2d())); }
        } }
    }
    /// `filter: drop-shadow(0 <dy>px <blur>px)` of a picture that is then drawn into `r`: the same shape, softened.
    pub fn image_shadow(&mut self, i: &Image, r: R, blur: f32, dy: f32, c: Colour) {
        let p = self.px(r);
        if p.w() <= 0. || p.h() <= 0. || i.w() == 0 || i.h() == 0 { return; }
        // Made small and drawn larger: soft as it is, it needs only so many pixels that the blur has two or three of them. Few sizes, so that a growing icon keeps its own.
        let want = 2.5 * r.w.max(r.h) / blur.max(0.1);
        let side = [32., 64.].into_iter().find(|s| *s >= want).unwrap_or(128.);
        let small = side / i.w().max(i.h()) as f32;
        let (w, h) = ((i.w() as f32 * small).round().max(1.), (i.h() as f32 * small).round().max(1.));
        // How soft, in pixels of the small picture and in steps of a sixth, so that a few are enough while an icon grows.
        let step = (((blur / r.w.max(1e-3) * w).clamp(0.2, 24.) * 10.).ln() / 1.17f32.ln()).round();
        let (sigma, step) = (1.17f32.powf(step) / 10., step as u32 | (side as u32) << 8);
        let rim = (sigma * 3.).ceil();
        let tone = self.dye(c);
        let Some(b) = self.pic(i, 200, step, tone, |i| {
            let (sw, sh, m) = (w as usize, h as usize, rim as usize);
            let s = shade::resize(i.bits(), i.w() as usize, i.h() as usize, sw, sh);
            let (tw, th) = (sw + 2 * m, sh + 2 * m);
            let mut a = vec![0u8; tw * th];
            for y in 0..sh { for x in 0..sw { a[(y + m) * tw + x + m] = s[(y * sw + x) * 4 + 3]; } }
            shade::blur(&mut a, tw, th, 1, sigma, false);
            Pixels::Own(tw as u32, th as u32, dyed(&a, tone))
        }) else { return };
        let (kx, ky, d) = (p.w() / w, p.h() / h, dy * self.at.k);
        let to = Px { l: p.l - rim * kx, t: p.t - rim * ky + d, r: p.r + rim * kx, b: p.b + rim * ky + d };
        unsafe { self.t.rt.DrawBitmap(&b, Some(&to.d2d()), c.a * self.at.alpha, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) }
    }

    // ---------- pictures ----------

    /// A picture for Direct2D, without a copy: it reads the pixels as long as it has the picture, and nobody changes them.
    fn bitmap(&self, p: Pixels) -> Option<ID2D1Bitmap> {
        let (w, h) = p.size();
        if w == 0 || h == 0 || p.bits().len() < (w * h * 4) as usize { return None; }
        let lent: IWICBitmapLock = Lent(p).into();
        let how = D2D1_BITMAP_PROPERTIES { pixelFormat: format(DXGI_FORMAT_B8G8R8A8_UNORM), dpiX: 96., dpiY: 96. };
        let mut made = None;
        unsafe { self.t.rt.CreateSharedBitmap(&IWICBitmapLock::IID, lent.as_raw(), Some(&how), &mut made) }.ok()?;
        made
    }
    /// A version of a picture, from the store or made now.
    fn pic(&self, i: &Image, kind: u8, more: u32, dye: u32, make: impl FnOnce(&Image) -> Pixels) -> Option<ID2D1Bitmap> {
        let key = (i.id(), kind, more, dye);
        if let Some(b) = self.kit.made.borrow_mut().pics.get(&key) { return Some(b); }
        let p = make(i);
        let n = p.bits().len();
        let b = self.bitmap(p)?;
        self.kit.made.borrow_mut().pics.put(key, b.clone(), n);
        Some(b)
    }
    /// The picture halved as often as it is still at least as large as it will be seen: the way of the browser, and no small picture flickers.
    /// ink: only its alpha, in this colour.
    fn sized(&self, i: &Image, w: f32, h: f32, ink: Option<u32>) -> Option<ID2D1Bitmap> {
        if i.w() == 0 || i.h() == 0 || w <= 0. || h <= 0. { return None; }
        let (mut n, mut iw, mut ih) = (0u8, i.w(), i.h());
        while iw as f32 / 2. >= w - 0.01 && ih as f32 / 2. >= h - 0.01 && iw > 1 && ih > 1 { n += 1; iw /= 2; ih /= 2; }
        // The colours of the screen are made once, of the size that is seen.
        let tones = self.tones.as_ref().filter(|_| ink.is_none() && !i.is_of_screen());
        self.pic(i, n + if ink.is_some() { 100 } else { 0 }, tones.is_some() as u32, ink.unwrap_or(0), |i| {
            if n == 0 && ink.is_none() && tones.is_none() { return Pixels::Of(i.clone()); }
            let (mut w, mut h) = (i.w() as usize, i.h() as usize);
            let mut own: Option<Vec<u8>> = None;
            for _ in 0..n { let (b, nw, nh) = shade::half(own.as_deref().unwrap_or(i.bits()), w, h); own = Some(b); (w, h) = (nw, nh); }
            let mut bits = own.unwrap_or_else(|| i.bits().to_vec());
            if let Some(t) = tones { t.pixels(&mut bits); }
            Pixels::Own(w as u32, h as u32, if let Some(c) = ink { dyed(&bits.iter().skip(3).step_by(4).copied().collect::<Vec<u8>>(), c) } else { bits })
        })
    }
    pub fn image(&mut self, i: &Image, r: R, opacity: f32) {
        let p = self.boxed(r);
        let Some(b) = self.sized(i, p.w(), p.h(), None) else { return };
        unsafe { self.t.rt.DrawBitmap(&b, Some(&p.d2d()), opacity * self.at.alpha, self.smooth(&b, p), None) }
    }
    /// A picture turned around its middle by so many degrees, as a clock turns. Its edges are only soft when it has a clear rim of a pixel or two.
    pub fn image_turned(&mut self, i: &Image, r: R, degrees: f32, opacity: f32) {
        let p = self.px(r);
        let Some(b) = self.sized(i, p.w(), p.h(), None) else { return };
        let ((s, c), x, y) = (degrees.to_radians().sin_cos(), (p.l + p.r) / 2., (p.t + p.b) / 2.);
        let m = Matrix3x2 { M11: c, M12: s, M21: -s, M22: c, M31: x - c * x + s * y, M32: y - s * x - c * y };
        self.moved(&m, |rt| unsafe { rt.DrawBitmap(&b, Some(&p.d2d()), opacity * self.at.alpha, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) });
    }
    /// A picture in its own size on whole pixels is copied as it is.
    fn smooth(&self, b: &ID2D1Bitmap, p: Px) -> D2D1_BITMAP_INTERPOLATION_MODE {
        let (s, w) = (unsafe { b.GetPixelSize() }, p.whole());
        let own = (p.w() - s.width as f32).abs() < 0.01 && (p.h() - s.height as f32).abs() < 0.01 && (p.l - w.l).abs() < 0.01 && (p.t - w.t).abs() < 0.01;
        if own { D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR } else { D2D1_BITMAP_INTERPOLATION_MODE_LINEAR }
    }
    /// Pixel for pixel, its corner at a pixel counted from where 0, 0 is now.
    pub(crate) fn stamp(&mut self, i: &Image, x: i32, y: i32) {
        let (l, t) = (near(self.at.x) + x as f32, near(self.at.y) + y as f32);
        let Some(b) = self.sized(i, i.w() as f32, i.h() as f32, None) else { return };
        let p = Px { l, t, r: l + i.w() as f32, b: t + i.h() as f32 };
        unsafe { self.t.rt.DrawBitmap(&b, Some(&p.d2d()), self.at.alpha, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None) }
    }
    pub fn image_round(&mut self, i: &Image, r: R, radius: f32, opacity: f32) {
        let p = self.boxed(r);
        if let Some(b) = self.papered(i, p, p, opacity) { self.fill_px(p, radius * self.at.k, &b); }
    }
    pub fn image_mac(&mut self, i: &Image, r: R, radius: f32, opacity: f32) {
        let p = self.boxed(r);
        let (Some(b), Some(g)) = (self.papered(i, p, p, opacity), self.mac_px(p, radius * self.at.k)) else { return };
        unsafe { self.t.rt.FillGeometry(&g, &b, None) }
    }
    /// A piece of a picture that lies over `whole`, seen only in `r`: glass over a wallpaper.
    pub fn image_window(&mut self, i: &Image, whole: R, r: R, radius: f32, opacity: f32) {
        let (w, p) = (self.px(whole), self.boxed(r));
        if let Some(b) = self.papered(i, w, p, opacity) { self.fill_px(p, radius * self.at.k, &b); }
    }
    fn papered(&self, i: &Image, whole: Px, _seen: Px, opacity: f32) -> Option<ID2D1BitmapBrush> {
        let b = self.sized(i, whole.w(), whole.h(), None)?;
        let s = unsafe { b.GetPixelSize() };
        let m = Matrix3x2 { M11: whole.w() / s.width as f32, M12: 0., M21: 0., M22: whole.h() / s.height as f32, M31: whole.l, M32: whole.t };
        let how = D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: self.smooth(&b, whole) };
        unsafe { self.t.rt.CreateBitmapBrush(&b, Some(&how), Some(&D2D1_BRUSH_PROPERTIES { opacity: opacity * self.at.alpha, transform: m })) }.ok()
    }
    /// Only the alpha of the picture, in one colour.
    pub fn image_mask(&mut self, i: &Image, r: R, c: Colour) {
        let p = self.boxed(r);
        let Some(b) = self.sized(i, p.w(), p.h(), Some(self.dye(c))) else { return };
        unsafe { self.t.rt.DrawBitmap(&b, Some(&p.d2d()), c.a * self.at.alpha, self.smooth(&b, p), None) }
    }

    // ---------- words ----------

    /// Letters are laid out for the scale of the screen; `zoom` only enlarges them, as in the browser.
    fn shaped(&self, s: &str, f: &Font) -> Option<(Rc<Line>, Said)> {
        let key: Said = (s.to_owned(), [(f.size * self.scale).to_bits(), u32::from(if f.cut == Cut::Plain { text::weight(f.weight) } else { f.weight }), (f.spacing * self.scale).to_bits()], f.tabular as u8 | (f.cut as u8) << 1);
        if let Some(l) = self.kit.made.borrow_mut().shapes.get(&key) { return Some((l, key)); }
        let l = Rc::new(text::shape(s, f, self.scale)?);
        self.kit.made.borrow_mut().shapes.put(key.clone(), l.clone(), 400 + s.len() * 40);
        Some((l, key))
    }
    pub fn measure(&self, s: &str, f: &Font) -> f32 { if s.is_empty() { 0. } else { self.shaped(s, f).map_or(0., |l| l.0.wide / self.scale) } }
    /// One line, in the middle of the height of `r` like a line of css that is so high. Too long: "…". Says how wide it became.
    pub fn text(&mut self, s: &str, f: &Font, r: R, c: Colour, a: Align) -> f32 {
        let one: String;
        let s = if s.contains(['\n', '\r', '\t']) { one = s.replace(['\n', '\r', '\t'], " "); &one } else { s };
        self.words(s, f, r, c, a, None, 0.)
    }
    /// `text-shadow: 0 <dy>px <blur>px` under a `text` that is drawn after it with the same words. Several shadows: several calls.
    #[allow(clippy::too_many_arguments)]
    pub fn text_shadow(&mut self, s: &str, f: &Font, r: R, blur: f32, dy: f32, c: Colour, a: Align) { self.words(s, f, r.moved(0., dy), c, a, None, blur); }
    /// The same under `lines`.
    #[allow(clippy::too_many_arguments)]
    pub fn lines_shadow(&mut self, s: &str, f: &Font, r: R, blur: f32, dy: f32, c: Colour, a: Align, max: usize) { self.many(s, f, r.moved(0., dy), c, a, max, blur); }
    /// What `text` would show in this width.
    pub fn cut(&self, s: &str, f: &Font, wide: f32) -> String {
        if self.measure(s, f) <= wide + 0.02 { s.to_owned() } else { self.dotted(s, f, wide) }
    }
    /// As much of it as leaves room for the dots, and the dots.
    fn dotted(&self, s: &str, f: &Font, wide: f32) -> String {
        let Some((l, _)) = self.shaped(s, f) else { return String::new() };
        let room = (wide - self.measure("\u{2026}", f)) * self.scale + 0.02;
        let (mut n, mut w) = (0, 0.);
        for g in &l.groups { if w + g.1 > room { break; } w += g.1; n += g.0; }
        let units: Vec<u16> = s.encode_utf16().take(n).collect();
        String::from_utf16_lossy(&units) + "\u{2026}"
    }
    /// `of`: the line stands where one that is so wide would stand. `blur`: as a shadow, 0: the letters themselves.
    #[allow(clippy::too_many_arguments)]
    fn words(&mut self, s: &str, f: &Font, r: R, c: Colour, a: Align, of: Option<f32>, blur: f32) -> f32 {
        if s.is_empty() || r.w <= 0. { return 0. }
        let Some((mut l, mut key)) = self.shaped(s, f) else { return 0. };
        let own = of.unwrap_or(l.wide / self.scale);
        if l.wide > r.w * self.scale + 0.02 {
            let Some(shorter) = self.shaped(&self.dotted(s, f, r.w), f) else { return 0. };
            (l, key) = shorter;
        }
        // The browser counts in 64ths of a pixel; a letter can jump by a quarter when we do not. A line that is too long begins at the left.
        let left = ((r.w * self.scale * 64.).floor() - (own * self.scale * 64.).ceil()).max(0.);
        let x = r.x + match a { Align::Left => 0., Align::Centre => (left / 2.).floor(), Align::Right => left } / 64. / self.scale;
        let up = text::baseline(f, f.size * self.scale, r.h * self.scale) / self.scale;
        self.put(&l, &key, x, r.y + up, c, blur);
        l.wide / self.scale
    }
    /// Draws a line that begins at x and stands on y.
    fn put(&mut self, l: &Rc<Line>, key: &Said, x: f32, y: f32, c: Colour, blur: f32) {
        let zoom = self.at.k / self.scale;
        let p = self.px(R::new(x, y, 0., 0.));
        let still = (zoom - 1.).abs() < 1e-4;
        if c.a * self.at.alpha <= 0. { return; }
        // Still: whole pixels and the place within one of them. Zoomed: made once at its own size and enlarged.
        let (left, base) = if still { ((p.l + 1e-3).floor(), near(p.t)) } else { (p.l, p.t) };
        let part = if still { ((p.l - left).max(0.) * 64.).round() / 64. } else { 0. };
        // The blur of css is twice the sigma.
        let soft = (blur / 2. * self.scale * 8.).round().clamp(0., 800.) as u16;
        let k: LineKey = (key.clone(), (part * 64.) as u8 | (self.tones.is_some() as u8) << 7, self.dye(c), soft);
        let kept = self.kit.made.borrow_mut().lines.get(&k);
        let d = kept.unwrap_or_else(|| {
            let d = Rc::new(text::draw(l, part, c, &|c| self.shown(c)).map(|m| softened(m, soft as f32 / 8., self.dye(c))).and_then(|m| Some(Drawn { x: m.x, y: m.y, w: m.w, h: m.h, bits: self.bitmap(Pixels::Own(m.w, m.h, m.bits))? })));
            let n = 800 + key.0.len() + d.as_ref().as_ref().map_or(0, |d| (d.w * d.h * 4) as usize);
            self.kit.made.borrow_mut().lines.put(k, d.clone(), n);
            d
        });
        let Some(d) = &*d else { return };
        let to = Px { l: left + d.x as f32 * zoom, t: base + d.y as f32 * zoom, r: left + (d.x as f32 + d.w as f32) * zoom, b: base + (d.y as f32 + d.h as f32) * zoom };
        let how = if still { D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR } else { D2D1_BITMAP_INTERPOLATION_MODE_LINEAR };
        unsafe { self.t.rt.DrawBitmap(&d.bits, Some(&to.d2d()), c.a * self.at.alpha, how, None); }
    }
    /// Up to `max` lines from the top of `r`, broken between words, the last one with "…". Says how many there are. Their height: `Font::line`.
    #[allow(clippy::too_many_arguments)]
    pub fn lines(&mut self, s: &str, f: &Font, r: R, c: Colour, a: Align, max: usize) -> usize {
        self.many(s, f, r, c, a, max, 0.)
    }
    #[allow(clippy::too_many_arguments)]
    fn many(&mut self, s: &str, f: &Font, r: R, c: Colour, a: Align, max: usize, blur: f32) -> usize {
        let high = if f.line > 0. { f.line } else { (f.size * 1.25).round() };
        let all = self.broken(s, f, r.w, max);
        for (i, (l, wide)) in all.iter().enumerate() { self.words(l, f, R::new(r.x, r.y + i as f32 * high, r.w, high), c, a, Some(*wide), blur); }
        all.len()
    }
    /// The lines that `lines` draws, and how wide each is (the last one: before it got its dots).
    pub fn broken(&self, s: &str, f: &Font, wide: f32, max: usize) -> Vec<(String, f32)> {
        if s.is_empty() || max == 0 || wide <= 0. { return vec![]; }
        let units: Vec<u16> = s.encode_utf16().collect();
        let all = text::wrap(&units, f, self.scale, wide * self.scale);
        let mut out: Vec<(String, f32)> = all.iter().take(max).map(|&(from, to)| {
            let l = String::from_utf16_lossy(&units[from..to.min(units.len())]);
            let w = self.measure(&l, f);
            (l, w)
        }).collect();
        if all.len() > max { if let Some(l) = out.last_mut() { l.0 = self.dotted(&l.0, f, wide); } }
        out
    }

    // ---------- signs ----------

    /// A sign of ours by its name in ui/icons.js, its middle at cx, cy. `size` is the font size.
    pub fn symbol(&mut self, name: &str, size: f32, cx: f32, cy: f32, c: Colour) { self.sign(crate::glyph(name), size, cx, cy, 0., c); }
    /// The soft shadow of a sign that is drawn after it, blur as with `text_shadow`: for `drop-shadow(0 0 1.5px)` it is 3.
    #[allow(clippy::too_many_arguments)]
    pub fn sign_shadow(&mut self, code: char, size: f32, cx: f32, cy: f32, blur: f32, dy: f32, c: Colour) {
        if let Some((l, key, x, y)) = self.signed(code, size, cx, cy + dy) { self.put(&l, &key, x, y, c, blur); }
    }
    /// A sign by its code (`battery`), `bold` css px thicker as with `-webkit-text-stroke`.
    #[allow(clippy::too_many_arguments)]
    pub fn sign(&mut self, code: char, size: f32, cx: f32, cy: f32, bold: f32, c: Colour) {
        if let Some((l, key, x, y)) = self.signed(code, size, cx, cy) { self.stand_sign(&l, &key, x, y, bold, c); }
    }
    /// The same, but it stands on the line `y` like a letter.
    pub(crate) fn sign_on(&mut self, code: char, size: f32, cx: f32, y: f32, bold: f32, c: Colour) {
        if let Some((l, key, x, _)) = self.signed(code, size, cx, y) { self.stand_sign(&l, &key, x, y, bold, c); }
    }
    fn stand_sign(&mut self, l: &Rc<Line>, key: &Said, x: f32, y: f32, bold: f32, c: Colour) {
        self.put(l, key, x, y, c, 0.);
        if bold <= 0. { return; }
        let p = self.px(R::new(x, y, 0., 0.));
        let zoom = self.at.k / self.scale;
        let at = Matrix3x2 { M11: zoom, M12: 0., M21: 0., M22: zoom, M31: ((p.l + 0.125) * 4.).floor() / 4., M32: near(p.t) };
        let made = || -> Result<ID2D1PathGeometry> { unsafe {
            let g = self.kit.f.CreatePathGeometry()?;
            let s = g.Open()?;
            text::outline(l, &s.cast()?)?;
            s.Close()?;
            Ok(g)
        } };
        let (Ok(g), Some(ink)) = (made(), self.ink(c)) else { return };
        // The browser corrects this line like letters: a light one comes out fatter.
        let more = 1. + 0.7 * text::which(c) as f32 / 7.;
        unsafe { self.t.rt.SetTransform(&at); self.t.rt.DrawGeometry(&g, ink, bold * self.scale * more, None); self.t.rt.SetTransform(&Matrix3x2::identity()); }
    }

    /// The line of a sign, and where it begins and stands.
    fn signed(&self, code: char, size: f32, cx: f32, cy: f32) -> Option<(Rc<Line>, Said, f32, f32)> {
        let key: Said = (code.to_string(), [(size * self.scale).to_bits(), 1, 0], 0);
        let kept = self.kit.made.borrow_mut().shapes.get(&key);
        let l = kept.or_else(|| { let l = Rc::new(text::sign(code, size * self.scale)?.0); self.kit.made.borrow_mut().shapes.put(key.clone(), l.clone(), 300); Some(l) })?;
        // The font reaches up by its whole size and not below the line.
        let px = size * self.scale;
        let up = (px.round() + ((px - px.round()) / 2.).floor()) / self.scale;
        let (x, y) = (cx - l.wide / self.scale / 2., cy - size / 2. + up);
        Some((l, key, x, y))
    }

    // ---------- outlines ----------

    fn geometry(&self, steps: &[Step]) -> Result<ID2D1PathGeometry> { unsafe {
        let g = self.kit.f.CreatePathGeometry()?;
        let s = g.Open()?;
        s.SetFillMode(D2D1_FILL_MODE_WINDING);
        let mut open = false;
        for step in steps {
            match *step {
                Step::Move(p) => { if open { s.EndFigure(D2D1_FIGURE_END_OPEN); } s.BeginFigure(v2(p.0, p.1), D2D1_FIGURE_BEGIN_FILLED); open = true; }
                Step::Line(p) => s.AddLine(v2(p.0, p.1)),
                Step::Curve(a, b, p) => s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: v2(a.0, a.1), point2: v2(b.0, b.1), point3: v2(p.0, p.1) }),
                Step::Arc { rx, ry, turn, large, clockwise, to } => s.AddArc(&D2D1_ARC_SEGMENT {
                    point: v2(to.0, to.1), size: D2D_SIZE_F { width: rx, height: ry }, rotationAngle: turn,
                    sweepDirection: if clockwise { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE }, arcSize: if large { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                }),
                Step::Close => { if open { s.EndFigure(D2D1_FIGURE_END_CLOSED); } open = false; }
            }
        }
        if open { s.EndFigure(D2D1_FIGURE_END_OPEN); }
        s.Close()?;
        Ok(g)
    } }
    /// The geometry of an svg path in its own units, and how it is laid into `r`.
    fn drawn(&self, path: &str, vw: f32, vh: f32, r: R) -> Option<(ID2D1PathGeometry, Matrix3x2)> {
        let kept = self.kit.made.borrow_mut().paths.get(&path.to_owned());
        let g = kept.or_else(|| {
            let g = self.geometry(&path::parse(path)).ok()?;
            self.kit.made.borrow_mut().paths.put(path.to_owned(), g.clone(), 300 + path.len() * 8);
            Some(g)
        })?;
        // As `preserveAspectRatio` without a word: as large as it fits, in the middle.
        let p = self.px(r);
        let k = (p.w() / vw).min(p.h() / vh);
        let (x, y) = ((p.l + p.r - vw * k) / 2., (p.t + p.b - vh * k) / 2.);
        // A drawing that stands still begins on a whole pixel and keeps its size.
        let (x, y) = if self.at.crisp { (near(x), near(y)) } else { (x, y) };
        Some((g, Matrix3x2 { M11: k, M12: 0., M21: 0., M22: k, M31: x, M32: y }))
    }
    fn moved(&self, m: &Matrix3x2, f: impl FnOnce(&ID2D1DCRenderTarget)) { unsafe { self.t.rt.SetTransform(m); f(&self.t.rt); self.t.rt.SetTransform(&Matrix3x2::identity()); } }
    /// An svg path, filled; its view box is laid into `r`.
    pub fn svg(&mut self, path: &str, view_w: f32, view_h: f32, r: R, c: Colour) {
        let Some((g, m)) = self.drawn(path, view_w, view_h, r) else { return };
        if let Some(b) = self.ink(c) { self.moved(&m, |rt| unsafe { rt.FillGeometry(&g, b, None) }); }
    }
    /// The same as a line; `width` in units of the view box, ends and corners are round.
    #[allow(clippy::too_many_arguments)]
    pub fn svg_line(&mut self, path: &str, view_w: f32, view_h: f32, r: R, width: f32, c: Colour) {
        let (Some((g, m)), Ok(ends)) = (self.drawn(path, view_w, view_h, r), self.round_ends()) else { return };
        if let Some(b) = self.ink(c) { self.moved(&m, |rt| unsafe { rt.DrawGeometry(&g, b, width, &ends) }); }
    }
    /// An svg path filled with a gradient between two points in units of the view box.
    #[allow(clippy::too_many_arguments)]
    pub fn svg_gradient(&mut self, path: &str, view_w: f32, view_h: f32, r: R, from: (f32, f32), to: (f32, f32), stops: &[(f32, Colour)]) {
        let (Some((g, m)), Some(b)) = (self.drawn(path, view_w, view_h, r), self.linear(from, to, stops)) else { return };
        self.moved(&m, |rt| unsafe { rt.FillGeometry(&g, &b, None) });
    }

    // ---------- what holds for all that follows ----------

    pub fn save(&mut self) { self.stack.push(self.at); self.at.open = self.open.len(); }
    pub fn restore(&mut self) {
        let Some(was) = self.stack.pop() else { return };
        self.shut(self.at.open);
        self.at = was;
    }
    fn shut(&mut self, to: usize) {
        while self.open.len() > to { unsafe { match self.open.pop() { Some(Open::Clip) => self.t.rt.PopAxisAlignedClip(), Some(Open::Layer) => self.t.rt.PopLayer(), None => {} } } }
    }
    /// By whole pixels of the screen, so that nothing is rounded.
    pub(crate) fn shift(&mut self, x: i32, y: i32) { self.at.x += x as f32; self.at.y += y as f32; }
    /// How far under the upper edge of a line that is `h` high the letters stand.
    pub(crate) fn stand(&self, f: &Font, h: f32) -> f32 { text::baseline(f, f.size * self.scale, h * self.scale) / self.scale }
    pub fn translate(&mut self, x: f32, y: f32) { self.at.x += x * self.at.k; self.at.y += y * self.at.k; }
    /// `k` times larger around the point cx, cy.
    pub fn zoom(&mut self, k: f32, cx: f32, cy: f32) { self.translate(cx, cy); self.at.k *= k.max(1e-4); self.translate(-cx, -cy); }
    /// Straight edges are cut on whole pixels.
    pub fn clip(&mut self, r: R, radius: f32) {
        let p = self.boxed(r);
        if radius <= 0. { unsafe { self.t.rt.PushAxisAlignedClip(&p.whole().d2d(), D2D1_ANTIALIAS_MODE_ALIASED) } self.open.push(Open::Clip); return; }
        let rr = (radius * self.at.k).min(p.w().max(0.) / 2.).min(p.h().max(0.) / 2.);
        let g = unsafe { self.kit.f.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT { rect: p.d2d(), radiusX: rr, radiusY: rr }) };
        self.layer(p, g.ok().and_then(|g| g.cast().ok()), 1.);
    }
    pub fn clip_mac(&mut self, r: R, radius: f32) {
        let p = self.boxed(r);
        let g = self.mac_px(p, radius * self.at.k).and_then(|g| g.cast().ok());
        self.layer(p, g, 1.);
    }
    fn layer(&mut self, p: Px, mask: Option<ID2D1Geometry>, opacity: f32) {
        let l = D2D1_LAYER_PARAMETERS { contentBounds: p.d2d(), geometricMask: ManuallyDrop::new(mask), maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, maskTransform: Matrix3x2::identity(), opacity, opacityBrush: ManuallyDrop::new(None), layerOptions: D2D1_LAYER_OPTIONS_NONE };
        unsafe { self.t.rt.PushLayer(&l, None); }
        drop(ManuallyDrop::into_inner(l.geometricMask));
        self.open.push(Open::Layer);
    }
    /// Everything drawn from now on is so much weaker, each thing for itself.
    pub fn opacity(&mut self, k: f32) { self.at.alpha *= k.clamp(0., 1.); }
    /// Everything drawn into `r` from now on fades as one picture, as `opacity` of css. Costs more.
    pub fn fade(&mut self, r: R, k: f32) {
        let p = self.px(r).whole();
        self.layer(p, None, k.clamp(0., 1.));
    }
    fn end(&mut self) -> Result<()> {
        self.shut(0);
        self.stack.clear();
        // Only once: `drop` comes after it.
        self.part = R::default();
        unsafe { self.t.rt.EndDraw(None, None) }
    }
}
impl Drop for Canvas { fn drop(&mut self) { if self.part != R::default() { let _ = self.end(); } } }

#[cfg(test)]
mod tests {
    use super::*;
    const RED: Colour = Colour::hex(0xff0000);
    fn alpha(i: &Image, x: u32, y: u32) -> u8 { i.pixel(x, y)[3] }

    #[test]
    fn edges_snap_to_whole_pixels_when_asked() {
        render(100., 40., 1.5, |c| {
            // 10.3 to 70.3 css px are 15.45 to 105.45 pixels: 15 and 105.
            assert_eq!(c.snap(R::new(10.3, 0., 60., 10.)), R::new(10., 0., 60., 10.));
            // A half goes up, as in Chromium: 1 css px is 1.5 pixels.
            let r = c.snap(R::new(1., 1., 1., 1.));
            assert!((r.x * 1.5 - 2.).abs() < 1e-4 && (r.w * 1.5 - 1.).abs() < 1e-4, "{r:?}");
            // Two boxes that touch still touch.
            for i in 0..50 { let x = i as f32 * 0.37; let (a, b) = (c.snap(R::new(x, 0., 7.1, 5.)), c.snap(R::new(x + 7.1, 0., 3., 5.))); assert!((a.right() - b.x).abs() < 1e-3); }
        });
        let i = render(20., 20., 1.5, |c| { c.crisp(true); c.fill(R::new(3.1, 3.1, 10., 10.), 0., RED); });
        assert_eq!((alpha(&i, 4, 10), alpha(&i, 5, 10), alpha(&i, 19, 10), alpha(&i, 20, 10)), (0, 255, 255, 0));
        let i = render(20., 20., 1.5, |c| c.fill(R::new(3.1, 3.1, 10., 10.), 0., RED));
        assert!((100..200).contains(&alpha(&i, 19, 10)), "not asked: the edge goes through the pixel");
    }

    #[test]
    fn what_is_too_long_ends_with_dots() {
        render(400., 60., 1.5, |c| {
            let f = Font::new(13., 500);
            let s = "Quarterly report and more.docx";
            let whole = c.measure(s, &f);
            assert_eq!(c.cut(s, &f, whole), s);
            for wide in [30., 60., 100., 150., whole - 0.5] {
                let short = c.cut(s, &f, wide);
                assert!(short.ends_with('\u{2026}') && c.measure(&short, &f) <= wide + 0.03, "{wide} {short}");
                assert!(s.starts_with(short.trim_end_matches('\u{2026}')));
                // One letter more would not have had room.
                let n = short.chars().count();
                assert!(c.measure(&(s.chars().take(n).collect::<String>() + "\u{2026}"), &f) > wide);
                assert!(c.text(s, &f, R::new(0., 0., wide, 16.), RED, Align::Right) <= wide + 0.03);
            }
            // Never through the middle of a sign.
            for wide in 10..60 { let t = c.cut("a\u{1F389}\u{1F389}\u{1F389}\u{1F389}b", &f, wide as f32); assert!(!t.contains('\u{FFFD}'), "{t:?}"); }
            let l = c.broken("Lease draft, the fourth version of the year.pdf", &Font::new(12., 500), 96., 2);
            assert_eq!(l.iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), ["Lease draft, the", "fourth version \u{2026}"]);
            assert_eq!(c.broken("one\ntwo", &f, 300., 9).len(), 2);
            assert_eq!((c.lines("", &f, R::new(0., 0., 90., 30.), RED, Align::Left, 2), c.text("", &f, R::new(0., 0., 90., 30.), RED, Align::Left)), (0, 0.));
        });
    }

    #[test]
    fn a_clip_holds_until_its_restore() {
        let i = render(40., 40., 1., |c| {
            c.save();
            c.clip(R::new(10., 10., 20., 20.), 8.);
            c.save();
            c.clip(R::new(0., 0., 20., 40.), 0.);
            c.fill(R::new(0., 0., 40., 40.), 0., RED);
            c.restore();
            c.fill(R::new(25., 0., 2., 40.), 0., RED);
            c.restore();
            c.fill(R::new(36., 36., 4., 4.), 0., RED);
        });
        assert_eq!((alpha(&i, 15, 20), alpha(&i, 22, 20), alpha(&i, 26, 20)), (255, 0, 255));
        assert_eq!((alpha(&i, 26, 5), alpha(&i, 10, 10), alpha(&i, 38, 38)), (0, 0, 255), "above, in the round corner, and after the end");
        // One restore too many, and one that is missing, do no harm.
        let i = render(4., 4., 1., |c| { c.restore(); c.save(); c.clip(R::new(0., 0., 1., 1.), 0.5); });
        assert_eq!(alpha(&i, 2, 2), 0);
    }

    #[test]
    fn moving_enlarging_and_fading() {
        let i = render(40., 20., 2., |c| {
            c.save(); c.translate(10., 0.); c.zoom(2., 2., 2.); c.opacity(0.5); c.fill(R::new(1., 1., 2., 2.), 0., RED); c.restore();
            c.save(); c.fade(R::new(20., 0., 20., 20.), 0.5); c.fill(R::new(20., 0., 10., 10.), 0., RED); c.fill(R::new(20., 0., 10., 10.), 0., RED); c.restore();
        });
        // 1 to 3, twice as large around 2, is 0 to 4; moved by 10, at two pixels each: 20 to 28.
        assert_eq!((alpha(&i, 19, 4), alpha(&i, 27, 4), alpha(&i, 28, 4)), (0, alpha(&i, 20, 4), 0));
        assert!((126..=129).contains(&alpha(&i, 22, 4)));
        assert!((126..=129).contains(&alpha(&i, 44, 4)), "two on each other fade as one");
    }

    #[test]
    fn pictures_keep_their_pixels() {
        let p = Image::from_rgba(3, 2, &[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 10, 20, 30, 255, 40, 50, 60, 128, 0, 0, 0, 0]);
        let i = render(3., 2., 1., |c| c.image(&p, R::new(0., 0., 3., 2.), 1.));
        for y in 0..2 { for x in 0..3 { assert_eq!(i.pixel(x, y), p.pixel(x, y)); } }
        assert_eq!((p.cut(1, 0, 4, 1).pixel(1, 0), p.cut(1, 0, 4, 1).pixel(3, 0)), ([0, 0, 255, 255], [0; 4]));
        assert_eq!((p.scaled(30, 20).w(), p.scaled(1, 1).h()), (30, 1));
        assert!(Image::decode(b"no picture").is_none());
        // Nothing of nothing.
        let none = Image::from_rgba(0, 0, &[]);
        render(4., 4., 1., |c| { c.image(&none, R::new(0., 0., 4., 4.), 1.); c.image_shadow(&none, R::new(0., 0., 4., 4.), 2., 0., RED); c.fill(R::new(0., 0., 0., 0.), 3., RED); c.shadow(R::new(0., 0., 0., 0.), 3., 3., 1., RED); });
    }
}
