//! Draws the parts of a screen that are always visible: Direct2D by the processor on layered windows, text by DirectWrite.
//! Everything is in css px; the scale of the screen is applied inside. How to use it: `render` and `open`.
mod canvas;
mod icons;
mod image;
mod kept;
pub mod menu;
mod names;
mod path;
pub mod screen;
mod shade;
mod text;
mod window;

pub use canvas::{forget, render, render_shown, Canvas};
pub use icons::{battery, glyph};
pub use image::Image;
pub use names::{number_of, reader, Act, Name, Role};
pub use window::{ON_THREAD, open_unseen, now, on_fault, open, Cursor, Face, Input, Look2, Sheet};

/// A place in css px.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }
impl R {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> R { R { x, y, w, h } }
    pub fn right(&self) -> f32 { self.x + self.w }
    pub fn bottom(&self) -> f32 { self.y + self.h }
    /// The middle.
    pub fn mid(&self) -> (f32, f32) { (self.x + self.w / 2., self.y + self.h / 2.) }
    pub fn has(&self, x: f32, y: f32) -> bool { x >= self.x && y >= self.y && x < self.right() && y < self.bottom() }
    /// Smaller by `d` on every side; larger when `d` is negative.
    pub fn inset(&self, d: f32) -> R { R { x: self.x + d, y: self.y + d, w: (self.w - 2. * d).max(0.), h: (self.h - 2. * d).max(0.) } }
    pub fn moved(&self, x: f32, y: f32) -> R { R { x: self.x + x, y: self.y + y, ..*self } }
    pub fn meets(&self, o: &R) -> bool { self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom() }
    /// The part of it that lies in the other one; nothing when they do not meet.
    pub fn cut(&self, o: &R) -> R { if !self.meets(o) { return R::default(); } let (x, y) = (self.x.max(o.x), self.y.max(o.y)); R { x, y, w: self.right().min(o.right()) - x, h: self.bottom().min(o.bottom()) - y } }
    /// The smallest place that holds both.
    pub fn with(&self, o: &R) -> R { let (x, y) = (self.x.min(o.x), self.y.min(o.y)); R { x, y, w: self.right().max(o.right()) - x, h: self.bottom().max(o.bottom()) - y } }
}

/// Red, green, blue and how dense, each 0 to 1, as written in css (not multiplied).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Colour { pub r: f32, pub g: f32, pub b: f32, pub a: f32 }
impl Colour {
    pub const WHITE: Colour = Colour::hex(0xffffff);
    pub const BLACK: Colour = Colour::hex(0);
    pub const CLEAR: Colour = Colour { r: 0., g: 0., b: 0., a: 0. };
    pub const fn hex(v: u32) -> Colour { Colour { r: (v >> 16 & 255) as f32 / 255., g: (v >> 8 & 255) as f32 / 255., b: (v & 255) as f32 / 255., a: 1. } }
    pub const fn rgb(r: u8, g: u8, b: u8) -> Colour { Colour { r: r as f32 / 255., g: g as f32 / 255., b: b as f32 / 255., a: 1. } }
    /// The same colour, so dense.
    pub const fn a(self, a: f32) -> Colour { Colour { a, ..self } }
    /// `color-mix(in srgb, self (1 - k), other k)`.
    pub fn mix(self, o: Colour, k: f32) -> Colour {
        let a = self.a + (o.a - self.a) * k;
        if a <= 0. { return Colour::CLEAR; }
        let m = |x: f32, y: f32| (x * self.a * (1. - k) + y * o.a * k) / a;
        Colour { r: m(self.r, o.r), g: m(self.g, o.g), b: m(self.b, o.b), a }
    }
}

/// Inter, or the first font of Windows that has a letter. Make it with `Font::new`: more may be added here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Font {
    /// css px
    pub size: f32,
    /// 400, 500, 600 or 700; 450 is 500 as in the pages
    pub weight: u16,
    /// css px between two letters. The pages have -.005em of their 13 px everywhere, also in larger text: -0.065.
    pub spacing: f32,
    /// All figures equally wide.
    pub tabular: bool,
    /// Height of one line in `lines`, css px; 0: 1.25 times the size.
    pub line: f32,
    pub cut: Cut,
}
/// Which letters: our own, or some that every Windows 11 has. Where one is missing the next best stands in, at last our own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cut {
    /// Inter
    #[default] Plain,
    /// The large thin figures of the clock and the weather (`--thin` in the css): Segoe UI Variable Display. One weight.
    Thin,
    /// Letters with feet, as in a book: Palatino Linotype. 400 or 700.
    Serif,
    /// The same, slanted like handwriting.
    Italic,
    /// As written with a pen: Segoe Print. 400 or 700.
    Hand,
    /// As on a board in a station: Bahnschrift, 300 to 700.
    Board,
}
impl Font {
    pub const fn new(size: f32, weight: u16) -> Font { Font { size, weight, spacing: -0.065, tabular: false, line: 0., cut: Cut::Plain } }
    /// `letter-spacing: <by>em`
    pub const fn em(self, by: f32) -> Font { Font { spacing: by * self.size, ..self } }
    pub const fn tabular(self) -> Font { Font { tabular: true, ..self } }
    pub const fn thin(self) -> Font { self.cut(Cut::Thin) }
    pub const fn cut(self, cut: Cut) -> Font { Font { cut, ..self } }
    pub const fn line(self, px: f32) -> Font { Font { line: px, ..self } }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align { #[default] Left, Centre, Right }
