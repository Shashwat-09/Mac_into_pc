//! The words that come when the pointer rests on something in the bar: `title` in the page. The mouse never sees this window.
use crate::native::hud::asked::Forced;
use vt_draw::{render, Align, Canvas, Colour, Face, Font, Input, Look2, Sheet, R};
use vt_win::Rect;

/// So long the pointer has to rest.
pub const REST: f64 = 500.;
/// So long it stays.
const STAY: f64 = 10_000.;
const WORDS: Font = Font::new(12., 400).line(16.);
const WIDE: f32 = 320.;
/// Around the words, and around the plate for its shadow.
const AIR: (f32, f32) = (8., 4.);
const ROOM: f32 = 8.;

pub enum Say { Go }
struct Hint { lines: Vec<String>, dark: bool, forced: Option<Forced> }

/// `at`: the pointer and the lower edge of the bar, pixels of the screen.
pub fn open<M: Send + 'static>(near: &Sheet<M>, text: String, at: (i32, i32), bar: Rect, scale: f32, dark: bool, forced: Option<Forced>) -> Result<Sheet<Say>, String> {
    let (mut lines, mut wide) = (vec![], 0f32);
    render(1., 1., scale, |c| for l in text.split('\n').map(str::trim).filter(|l| !l.is_empty()).take(6) { for (l, w) in c.broken(l, &WORDS, WIDE, 4) { wide = wide.max(w); lines.push(l); } });
    let (w, h) = (wide.min(WIDE).ceil() + 2. * (AIR.0 + ROOM), lines.len() as f32 * 16. + 2. * (AIR.1 + ROOM));
    let look = Look2 { title: "Mac_into_pc hint", topmost: true, through: true, focusable: false, class: "MacIntoPcHint" };
    let s = near.beside(look, move |s: &Sheet<Say>| { s.after(STAY, Say::Go); Hint { lines, dark, forced } })?;
    let px = |v: f32| (v * scale).round() as i32;
    let x = (at.0 + px(10. - ROOM)).min(bar.x + bar.w - px(w)).max(bar.x);
    s.place(x, at.1 + px(6. - ROOM), px(w), px(h));
    s.show(true);
    Ok(s)
}
impl Hint {
    fn draw(&self, c: &mut Canvas, whole: R) {
        let (r, k) = (whole.inset(ROOM), Colour::BLACK);
        let (ground, ink, edge) = match self.forced {
            Some(f) => (f.canvas, f.text, f.border),
            None if self.dark => (Colour::hex(0x2c2c2c), Colour::WHITE.a(0.92), Colour::WHITE.a(0.14)),
            None => (Colour::hex(0xf7f7f7), Colour::hex(0x15141a), k.a(0.12)),
        };
        c.crisp(true);
        c.shadow(r, 5., 7., 2., k.a(0.22));
        c.fill(r, 5., ground);
        c.stroke(r, 5., 1., edge);
        for (i, l) in self.lines.iter().enumerate() { c.text(l, &WORDS, R::new(r.x + AIR.0, r.y + AIR.1 + 16. * i as f32, r.w - 2. * AIR.0 + 1., 16.), ink, Align::Left); }
    }
}
impl Face for Hint {
    type Msg = Say;
    fn paint(&mut self, c: &mut Canvas, _: f64) -> bool {
        // The window is exactly as large as was reckoned.
        let (w, h) = (self.lines.iter().map(|l| c.measure(l, &WORDS)).fold(0f32, f32::max).min(WIDE).ceil() + 2. * (AIR.0 + ROOM), self.lines.len() as f32 * 16. + 2. * (AIR.1 + ROOM));
        self.draw(c, R::new(0., 0., w, h));
        false
    }
    fn input(&mut self, _: Input, _: &Sheet<Say>) {}
    fn told(&mut self, _: Say, s: &Sheet<Say>) { s.close(); }
}
