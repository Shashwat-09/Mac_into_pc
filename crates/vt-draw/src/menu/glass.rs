//! The glass of a menu out of a blurred picture of the screen: the rules of ui/glass.js for one small sheet. Whoever changes one changes both.
use crate::{Image, R};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

static AMOUNT: AtomicU32 = AtomicU32::new(0x3f000000); // 0.5
pub fn set_amount(k: f32) { AMOUNT.store(k.clamp(0., 1.).to_bits(), Relaxed); }
pub fn amount() -> f32 { f32::from_bits(AMOUNT.load(Relaxed)) }

type Rgb = [f32; 3];
const WHITE: Rgb = [255.; 3];
fn light(v: f32) -> f32 { let v = v / 255.; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } }
fn lum(c: Rgb) -> f32 { 0.2126 * light(c[0]) + 0.7152 * light(c[1]) + 0.0722 * light(c[2]) }
fn contrast(a: Rgb, b: Rgb) -> f32 { let (x, y) = (lum(a), lum(b)); (x.max(y) + 0.05) / (x.min(y) + 0.05) }
fn mix(a: Rgb, b: Rgb, k: f32) -> Rgb { [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k) }
fn vivid(c: Rgb, k: f32) -> Rgb { let g = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]; c.map(|v| (g + (v - g) * k).clamp(0., 255.)) }
fn smooth(a: f32, b: f32, v: f32) -> f32 { let t = ((v - a) / (b - a)).clamp(0., 1.); t * t * (3. - 2. * t) }

/// The picture lies over the whole screen of `screen` css px.
pub struct Behind<'a> { pub i: &'a Image, pub screen: (f32, f32) }
impl Behind<'_> {
    fn at(&self, x: f32, y: f32) -> Rgb {
        let (w, h) = (self.i.w() as usize, self.i.h() as usize);
        let (u, v) = ((x / self.screen.0 * w as f32 - 0.5).clamp(0., w as f32 - 1.), (y / self.screen.1 * h as f32 - 0.5).clamp(0., h as f32 - 1.));
        let (l, t) = (u as usize, v as usize);
        let (r, b, a, c) = ((l + 1).min(w - 1), (t + 1).min(h - 1), u.fract(), v.fract());
        let px = self.i.bits();
        let p = |x: usize, y: usize, n: usize| px[(y * w + x) * 4 + n] as f32;
        [2, 1, 0].map(|n| { let (up, low) = (p(l, t, n) + (p(r, t, n) - p(l, t, n)) * a, p(l, b, n) + (p(r, b, n) - p(l, b, n)) * a); up + (low - up) * c })
    }
}
/// The least tint with which quiet words can be read over nearly all of it: its colour and how dense.
fn tint(b: &Behind, r: R, dark: bool, amount: f32) -> (Rgb, f32) {
    const COVER: f32 = 0.12; // menus lie over words and pictures and must be calm
    let (lively, ink, quiet, well, glass, smoke) = if dark { (1.25, WHITE, 0.82, 0.13, 0.3, 0.68) } else { (1.08, [21., 20., 26.], 0.78, 0., 0.34, 0.74) };
    let step = (r.w * r.h / 500.).sqrt().max(3.);
    let mut all = vec![];
    let mut y = r.y + 1.5;
    while y < r.bottom() { let mut x = r.x + 1.5; while x < r.right() { all.push(vivid(b.at(x, y), lively)); x += step; } y += step; }
    let n = all.len().max(1) as f32;
    let avg = all.iter().fold([0.; 3], |a: Rgb, c| [a[0] + c[0], a[1] + c[1], a[2] + c[2]]).map(|v| v / n);
    let c = if dark { vivid(avg, 0.7).map(|v| v * 0.26) } else { mix(avg, WHITE, 0.86) };
    let mut a = COVER + if amount <= 0.5 { 0.12 + (glass - 0.12) * amount * 2. } else { glass + (smoke - glass) * (amount - 0.5) * 2. };
    loop {
        a = a.min(1.);
        let bad = all.iter().filter(|s| { let g = mix(mix(**s, c, a), WHITE, well); contrast(mix(g, ink, quiet), g) < 4.6 }).count();
        if bad <= all.len() / 50 || a >= 1. { return (c, a); }
        a += 0.03;
    }
}

/// A picture and where its corner lies, pixels of the screen.
pub struct Pane { pub i: Image, pub x: i32, pub y: i32 }

/// The glass at `r` (css px of the screen), `k` pixels for one css px, with round corners. The first box of a menu, `main`, begins on a whole pixel; a
/// second one lies where it belongs beside that, so its edge may go through a pixel: one plate of glass carries both in the pages. `plate`: all that one tint is
/// chosen for.
#[allow(clippy::too_many_arguments)]
pub fn pane(b: &Behind, r: R, main: R, plate: R, radius: f32, k: f32, dark: bool, amount: f32) -> Pane {
    let near = |v: f32| (v * k + 0.5).floor();
    let (exact_x, exact_y) = (near(main.x) + (r.x - main.x) * k, near(main.y) + (r.y - main.y) * k);
    let (left, top) = (exact_x.floor(), exact_y.floor());
    let (dx, dy) = ((exact_x - left) / k, (exact_y - top) / k);
    let (w, h) = ((exact_x + r.w * k - left - 1e-3).ceil().max(1.) as usize, (exact_y + r.h * k - top - 1e-3).ceil().max(1.) as usize);
    let done = |bits| Pane { i: b.i.with_bits(w as u32, h as u32, bits), x: left as i32, y: top as i32 };
    if b.i.w() == 0 || b.i.h() == 0 { return done(vec![]); }
    let (tone, alpha) = tint(b, plate, dark, amount);
    let (cw, ch) = (r.w, r.h);
    let (hw, hh, small) = (cw / 2., ch / 2., cw.min(ch));
    // How far outside of the edge a point is.
    let out = |x: f32, y: f32| { let (x, y) = ((x - hw).abs() - hw + radius, (y - hh).abs() - hh + radius); let (p, q) = (x.max(0.), y.max(0.)); (p * p + q * q).sqrt() + x.max(y).min(0.) - radius };
    let (deep, shine, lively) = ((small * 0.32).min(20.), 1. - 0.5 * smooth(150., 260., small), if dark { 1.25 } else { 1.08 });
    // Inside of the rim every pixel is the soft picture with its tint: there both are laid over a row of that small picture at once.
    let (iw, ih) = (b.i.w() as usize, b.i.h() as usize);
    let (kx, ky) = (iw as f32 / b.screen.0, ih as f32 / b.screen.1);
    let far = deep.max(8.) + 0.7;
    let row = |j: usize, line: &mut [u8], small: &mut [Rgb]| {
        let y = (j as f32 + 0.5) / k - dy;
        let deep_in = y > far && ch - y > far;
        // Between the round corners the rim follows the straight sides.
        let (from, to) = if deep_in { (((far + dx) * k).ceil() as usize, (((cw - far + dx) * k).floor().max(0.)) as usize) } else { (w, w) };
        let (from, to) = (from.min(w), to.clamp(from.min(w), w));
        let dye = |c: Rgb, a: f32| { let g = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]; [0, 1, 2].map(|n| { let v = g + (c[n] - g) * lively; v + (tone[n] - v) * a }) };
        if to > from {
            let v = ((top + j as f32 + 0.5) / k * ky - 0.5).clamp(0., ih as f32 - 1.);
            let (t, f) = (v as usize, v.fract());
            let (up, low) = (&b.i.bits()[t * iw * 4..][..iw * 4], &b.i.bits()[(t + 1).min(ih - 1) * iw * 4..][..iw * 4]);
            let u = |i: usize| ((left + i as f32 + 0.5) / k * kx - 0.5).clamp(0., iw as f32 - 1.);
            let (first, last) = (u(from) as usize, (u(to - 1) as usize + 1).min(iw - 1));
            for x in first..=last { small[x] = dye([2, 1, 0].map(|n| up[x * 4 + n] as f32 + (low[x * 4 + n] as f32 - up[x * 4 + n] as f32) * f), alpha); }
            for i in from..to {
                let u = u(i);
                let (l, f) = (u as usize, u.fract());
                let (p, q) = (small[l], small[(l + 1).min(last)]);
                let o = &mut line[i * 4..i * 4 + 4];
                for n in 0..3 { o[2 - n] = (p[n] + (q[n] - p[n]) * f + 0.5).clamp(0., 255.) as u8; }
                o[3] = 255;
            }
        }
        for i in (0..from).chain(to..w) {
            let x = (i as f32 + 0.5) / k - dx;
            let d = -out(x, y);
            let there = (d * k + 0.5).clamp(0., 1.);
            if there <= 0. { continue; }
            let (mut ax, mut ay, mut a, mut add) = (0., 0., alpha, 0.);
            if d < deep.max(8.) {
                let (gx, gy) = (out(x + 0.6, y) - out(x - 0.6, y) + 1e-5, out(x, y + 0.6) - out(x, y - 0.6) + 1e-5);
                let long = (gx * gx + gy * gy).sqrt();
                let (ox, oy, bend) = (gx / long, gy / long, (1. - d / deep).clamp(0., 1.).powi(3));
                // Light falls from above, a little from the left; the lower edge catches what comes through.
                let side = ox * -0.28 + oy * -0.96;
                let (line, glow) = (1. - smooth(0.2, 1.15, (d - 0.6).abs()), 1. - smooth(0., 8., d));
                let hit = 0.07 + 0.93 * side.max(0.).powf(1.4) + 0.66 * (-side).max(0.).powi(2);
                add = (line * hit * if dark { 0.24 } else { 0.18 } + glow * glow * hit * 0.05) * shine;
                if !dark { add -= glow * glow * (1. - side.max(0.)) * 0.035; }
                (ax, ay, a) = (ox * bend * deep * 2.3, oy * bend * deep * 2.3, alpha * (1. - bend * 0.45));
            }
            let c = dye(b.at((left + i as f32 + 0.5) / k - ax, (top + j as f32 + 0.5) / k - ay), a);
            let o = &mut line[i * 4..i * 4 + 4];
            for n in 0..3 { o[2 - n] = ((c[n] + add * 255.).clamp(0., 255.) * there + 0.5) as u8; }
            o[3] = (there * 255. + 0.5) as u8;
        }
    };
    let mut bits = vec![0u8; w * h * 4];
    // Three parts at once: the menu waits for this.
    let part = h.div_ceil(3);
    std::thread::scope(|s| {
        for (n, rows) in bits.chunks_mut(part * w * 4).enumerate() {
            let row = &row;
            s.spawn(move || { let mut small = vec![[0f32; 3]; iw]; for (j, line) in rows.chunks_exact_mut(w * 4).enumerate() { row(n * part + j, line, &mut small); } });
        }
    });
    done(bits)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn words_can_be_read_on_it() {
        for (grey, dark) in [(20u8, true), (128, true), (255, true), (0, false), (128, false), (255, false)] {
            let i = Image::from_rgba(40, 30, &[grey, grey, grey, 255].repeat(1200));
            let p = pane(&Behind { i: &i, screen: (120., 90.) }, R::new(10., 10., 80., 60.), R::new(10., 10., 80., 60.), R::new(10., 10., 80., 60.), 12., 1.5, dark, 0.5).i;
            let c = p.pixel(60, 45);
            let (g, ink) = (c.map(|v| v as f32), if dark { WHITE } else { [21., 20., 26.] });
            assert!(contrast(mix([g[0], g[1], g[2]], ink, 0.78), [g[0], g[1], g[2]]) > 4.4, "{grey} {dark} {c:?}");
            assert_eq!((p.pixel(0, 0)[3], c[3], p.w(), p.h()), (0, 255, 120, 90));
        }
    }
}
