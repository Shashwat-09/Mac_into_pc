//! A picture in memory: premultiplied BGRA behind an `Arc`, so a clone costs nothing and can go to another thread.
use crate::shade;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

/// Its colours are sRGB, or those of the screen (`of_screen`).
#[derive(Clone)]
pub struct Image(Arc<Pixels>, bool);
/// id: for what the canvas has made of it.
struct Pixels { w: u32, h: u32, bits: Vec<u8>, id: u64 }

impl Image {
    /// png, jpeg or bmp
    pub fn decode(bytes: &[u8]) -> Option<Image> {
        let i = ::image::load_from_memory(bytes).ok()?.into_rgba8();
        Some(Image::from_rgba(i.width(), i.height(), i.as_raw()))
    }
    /// Rows from the top, not multiplied. What is missing in `rgba` is transparent.
    pub fn from_rgba(w: u32, h: u32, rgba: &[u8]) -> Image {
        let mut bits = Vec::with_capacity((w * h * 4) as usize);
        for p in rgba.as_chunks::<4>().0.iter().take((w * h) as usize) {
            let a = p[3] as u32;
            let m = |v: u8| ((v as u32 * a + 127) / 255) as u8;
            bits.extend_from_slice(&[m(p[2]), m(p[1]), m(p[0]), p[3]]);
        }
        bits.resize((w * h * 4) as usize, 0);
        Image::from_bgra(w, h, bits)
    }
    /// As Direct2D and GDI have it: premultiplied blue, green, red, alpha.
    pub fn from_bgra(w: u32, h: u32, mut bits: Vec<u8>) -> Image {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        bits.resize((w * h * 4) as usize, 0);
        Image(Arc::new(Pixels { w, h, bits, id: NEXT.fetch_add(1, Relaxed) }), false)
    }
    pub(crate) fn id(&self) -> u64 { self.0.id }
    /// This was copied from the screen, or from the window of a program: its colours are those of the screen already and are drawn as they are.
    pub fn of_screen(self) -> Image { Image(self.0, true) }
    pub fn is_of_screen(&self) -> bool { self.1 }
    /// Other pixels in place of its own (as `bits` has them), of the same kind: what was copied from the screen stays that.
    pub fn with_bits(&self, w: u32, h: u32, bits: Vec<u8>) -> Image { Image(Image::from_bgra(w, h, bits).0, self.1) }
    pub fn w(&self) -> u32 { self.0.w }
    pub fn h(&self) -> u32 { self.0.h }
    /// Premultiplied blue, green, red, alpha, rows from the top.
    pub fn bits(&self) -> &[u8] { &self.0.bits }
    /// Red, green, blue, alpha of one pixel, not multiplied.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        if x >= self.w() || y >= self.h() { return [0; 4]; }
        let i = ((y * self.w() + x) * 4) as usize;
        let p = &self.bits()[i..i + 4];
        let m = |v: u8| (v as u32 * 255 + p[3] as u32 / 2).checked_div(p[3] as u32).unwrap_or(0).min(255) as u8;
        [m(p[2]), m(p[1]), m(p[0]), p[3]]
    }
    pub fn save_png(&self, path: impl AsRef<Path>) -> Result<(), String> {
        let mut rgba = Vec::with_capacity(self.bits().len());
        for y in 0..self.h() { for x in 0..self.w() { rgba.extend_from_slice(&self.pixel(x, y)); } }
        ::image::save_buffer(path, &rgba, self.w(), self.h(), ::image::ExtendedColorType::Rgba8).map_err(|e| e.to_string())
    }
    /// Another size in good quality.
    pub fn scaled(&self, w: u32, h: u32) -> Image {
        if (w, h) == (self.w(), self.h()) { return self.clone(); }
        let (w, h) = (w.max(1), h.max(1));
        self.with_bits(w, h, shade::resize(self.bits(), self.w() as usize, self.h() as usize, w as usize, h as usize))
    }
    /// Softened as `filter: blur(<px>px)` of css does it (px of this picture); the edge does not fade.
    pub fn blurred(&self, px: f32) -> Image {
        let mut b = self.bits().to_vec();
        shade::blur(&mut b, self.w() as usize, self.h() as usize, 4, px, true);
        self.with_bits(self.w(), self.h(), b)
    }
    /// A piece of it; what lies outside is transparent.
    pub fn cut(&self, x: u32, y: u32, w: u32, h: u32) -> Image {
        let mut out = vec![0u8; (w * h * 4) as usize];
        let n = w.min(self.w().saturating_sub(x)) as usize * 4;
        for j in 0..h.min(self.h().saturating_sub(y)) {
            let (to, from) = ((j * w * 4) as usize, (((y + j) * self.w() + x) * 4) as usize);
            if n > 0 { out[to..to + n].copy_from_slice(&self.bits()[from..from + n]); }
        }
        self.with_bits(w, h, out)
    }
}
