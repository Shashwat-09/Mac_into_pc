//! Our glass, drawn by the processor: ui/glass.js for the parts that have no browser. One still picture of what lies behind a sheet goes
//! in, out comes a lens, soft in the middle, bent and bright at the rim. The numbers are those of glass.js: whoever changes one changes both.
//!
//! `Ground` is that picture, blurred once. `pane` makes the glass of a sheet from it, `lay` draws the sheet with its shade.
use crate::{backdrop, settings::{Skin, Theme}, state::{lock, AppState}};
use std::sync::{Arc, OnceLock};
use tauri::{AppHandle, Manager};
use vt_draw::{Canvas, Colour, Image, R};
use vt_win::Rect;

use super::asked;

// ---------- which ink, and how much tint ----------
/// Red, green, blue, 0 to 255.
type Rgb = [f64; 3];
const WHITE: Rgb = [255.; 3];
const INK: Rgb = [21., 20., 26.];
const TARGET: f64 = 4.6;

/// The light of a colour channel. From a table: `solve` asks for it some hundred thousand times.
fn lin(v: f64) -> f64 {
    static TABLE: OnceLock<Vec<f64>> = OnceLock::new();
    let t = TABLE.get_or_init(|| (0..=4097).map(|i| { let v = i as f64 / 4096.; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } }).collect());
    let at = (v / 255.).clamp(0., 1.) * 4096.;
    let i = at as usize;
    t[i] + (t[i + 1] - t[i]) * (at - i as f64)
}
pub fn lum(c: Rgb) -> f64 { 0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2]) }
pub fn contrast(a: Rgb, b: Rgb) -> f64 { let (x, y) = (lum(a), lum(b)); (x.max(y) + 0.05) / (x.min(y) + 0.05) }
fn mix(a: Rgb, b: Rgb, k: f64) -> Rgb { [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k) }
fn vivid(c: Rgb, k: f64) -> Rgb { let g = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]; c.map(|v| (g + (v - g) * k).clamp(0., 255.)) }

/// What the user wants of all glass: the settings, the light of the desktop, and what was asked of Windows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wish {
    /// Some(true): white words whatever lies behind, Some(false): black ones. None: as it suits.
    pub dark: Option<bool>,
    pub skin: Skin,
    /// When both suit.
    pub usual: bool,
    /// The slider "Liquid Glass", 0 (clear) to 1 (tinted).
    pub amount: f64,
}
impl Wish {
    pub fn of(app: &AppHandle) -> Wish {
        let st = app.state::<AppState>();
        let (theme, skin, amount) = { let s = lock(&st.settings); (s.theme, s.skin, s.glass_amount) };
        let usual = lock(&st.look).dark;
        let dark = match theme { Theme::Auto => None, Theme::Dark => Some(true), Theme::Light => Some(false) };
        Wish { dark, skin: if asked::opaque() || asked::contrast() { Skin::Solid } else { skin }, usual, amount: (amount as f64 / 100.).clamp(0., 1.) }
    }
}
/// What is special about a sheet. As a rule nothing: `Sort::default()`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sort {
    /// No text stands on it, only marks, which need 3:1.
    pub bare: bool,
    /// More tint than the text needs, for menus (.12): they lie over words and pictures and must be calm.
    pub cover: f64,
    /// The most light (0 to 1, as `lum` counts) that may come through; then no tint is needed for white words.
    pub cap: f64,
    /// A trace of white over dark glass, of black over light glass, 1 px inside the edge: so dense (dark, light).
    pub trace: (f32, f32),
}

/// lively: how much stronger the colours behind come through. quiet: opacity of secondary text. well: the lightest fill text stands on.
struct Tone { lively: f64, ink: Rgb, quiet: f64, well: f64, floor: [f64; 3] }
const DARK: Tone = Tone { lively: 1.25, ink: WHITE, quiet: 0.82, well: 0.13, floor: [0.3, 0.68, 1.] };
const LIGHT: Tone = Tone { lively: 1.08, ink: INK, quiet: 0.78, well: 0., floor: [0.34, 0.74, 1.] };

/// dark: white words. white: a light sheet over white, where white wells cannot be seen. over: more tint than it had to begin with.
/// lively: how much stronger the colours behind come through. thin: a plain pane, see `clear_tint`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tint { pub dark: bool, pub colour: Rgb, pub alpha: f64, pub white: bool, over: f64, lively: f64, thin: bool }

/// The least tint with which the quiet text passes over (nearly) all samples.
fn need(raw: &[Rgb], dark: bool, skin: Skin, sort: &Sort, amount: f64, capped: bool) -> Tint {
    let t = if dark { &DARK } else { &LIGHT };
    let samples: Vec<Rgb> = raw.iter().map(|c| vivid(*c, t.lively)).collect();
    let sum = samples.iter().fold([0.; 3], |a, c| [a[0] + c[0], a[1] + c[1], a[2] + c[2]]);
    let avg = sum.map(|v| v / samples.len() as f64);
    let colour = if capped { vivid(avg, 0.8).map(|v| v * 0.51) } else if dark { vivid(avg, 0.7).map(|v| v * 0.26) } else { mix(avg, WHITE, 0.86) };
    let bad = (samples.len() as f64 * 0.02) as usize;
    let [glass, smoke, solid] = t.floor;
    let glassy = if amount <= 0.5 { 0.12 + (glass - 0.12) * amount * 2. } else { glass + (smoke - glass) * (amount - 0.5) * 2. };
    let floor = match skin {
        Skin::Glass if capped => 0.3 + 0.5 * amount,
        Skin::Glass if sort.bare => 0.1 + 0.5 * (amount - 0.5).max(0.),
        Skin::Glass => glassy + sort.cover,
        Skin::Smoke => smoke,
        Skin::Solid => solid,
    };
    let (quiet, well) = if sort.bare { (1., 0.) } else { (t.quiet, t.well) };
    let target = if capped { 1. } else if sort.bare { 3.1 } else { TARGET };
    let mut a = floor;
    loop {
        a = a.min(1.);
        let mut fails = 0;
        for s in &samples {
            let ground = mix(mix(*s, colour, a), WHITE, well);
            if contrast(mix(ground, t.ink, quiet), ground) < target { fails += 1; if fails > bad { break; } }
        }
        if fails <= bad || a >= 1. { return Tint { dark, colour, alpha: a, over: a - floor, white: avg.iter().all(|v| *v > 228.), lively: if capped { 1.12 } else { t.lively }, thin: false }; }
        a += 0.03;
    }
}
/// Light or dark, and how dense. `samples`: what lies behind, blurred.
pub fn solve(samples: &[Rgb], wish: &Wish, sort: &Sort) -> Tint {
    let usual = [if wish.usual { [40., 38., 50.] } else { [225., 224., 232.] }];
    let samples = if samples.is_empty() { &usual } else { samples };
    if let Some(dark) = wish.dark { return need(samples, dark, wish.skin, sort, wish.amount, sort.cap > 0.); }
    let (d, l) = (need(samples, true, wish.skin, sort, wish.amount, false), need(samples, false, wish.skin, sort, wish.amount, false));
    if (d.over - l.over).abs() < 0.07 { if wish.usual { d } else { l } } else if d.over < l.over { d } else { l }
}

/// The clear glass of the app switcher. The numbers of the light one are measured on a Mac: over white it is 229, over a dark window (44, 50, 61)
/// it is (70, 76, 90), a blue folder is a bit bluer in it. `more`: what comes on top when the name needs a denser one.
struct Clear { base: f64, more: f64, floor: [f64; 3], ink: Rgb }
const CLEAR_DARK: Clear = Clear { base: 44., more: 16., floor: [0.5, 0.72, 1.], ink: WHITE };
const CLEAR_LIGHT: Clear = Clear { base: 149., more: 250., floor: [0.255, 0.74, 1.], ink: INK };
const VIVID: f64 = 1.65;
/// It gets denser only when the name cannot be read on most of the line where names stand. A smaller part, as where a dark window reaches under a
/// light sheet, stays as clear as on the Mac: there the name brings a veil of its own (native/switcher.rs).
const MOST: f64 = 0.8;
/// `line`: what lies behind the line with the names.
fn clear(line: &[Rgb], wish: &Wish) -> Tint {
    let usual = [if wish.usual { [40., 38., 50.] } else { [225., 224., 232.] }];
    let line = if line.is_empty() { &usual } else { line };
    let one = |dark: bool| {
        let t = if dark { &CLEAR_DARK } else { &CLEAR_LIGHT };
        let [glass, smoke, solid] = t.floor;
        let floor = match wish.skin {
            Skin::Glass => glass * (0.5 + wish.amount.min(0.5)) + (smoke - glass) * (wish.amount - 0.5).max(0.) * 2.,
            Skin::Smoke => smoke,
            Skin::Solid => solid,
        };
        let colour = |a: f64| (t.base * a.min(floor) + t.more * (a - floor).max(0.)) / a;
        let read = |a: f64| line.iter().filter(|c| contrast(mix(vivid(**c, VIVID), [colour(a); 3], a), t.ink) >= TARGET).count() as f64 / line.len() as f64;
        let (first, mut a) = (read(floor), floor);
        while a < 1. && read(a) < MOST { a = (a + 0.02).min(1.); }
        (Tint { dark, colour: [colour(a); 3], alpha: a, white: false, over: a - floor, lively: VIVID, thin: true }, first)
    };
    match wish.dark {
        Some(dark) => one(dark).0,
        None => { let ((d, on_dark), (l, on_light)) = (one(true), one(false)); if if (on_dark - on_light).abs() < 0.07 { wish.usual } else { on_dark > on_light } { d } else { l } }
    }
}

// ---------- the picture behind, blurred ----------
/// How soft the middle of a glass is, css px, unless its sheet asks for another (`soft`).
pub const SOFT: f32 = 27.;
/// Blue, green, red, rows from the top.
struct Small { w: usize, h: usize, px: Vec<u8> }
/// What lies behind a sheet: once soft, for the middle of the glass, and once nearly clear, for its rim. `map`: where it lies, css px from the
/// upper left corner of the sheet.
/// `screen`: copied from the screen, so in its colours already, and so is the glass made of it.
pub struct Ground { soft: Small, clear: Small, map: R, screen: bool }

impl Small {
    /// One row between two of its own, in floats.
    fn row(&self, v: f32, to: &mut [f32]) {
        let v = v.clamp(0., (self.h - 1) as f32);
        let (a, k) = (v as usize, v.fract());
        let (up, low) = (&self.px[a * self.w * 3..][..self.w * 3], &self.px[(a + 1).min(self.h - 1) * self.w * 3..][..self.w * 3]);
        for ((o, a), b) in to.iter_mut().zip(up).zip(low) { *o = *a as f32 + (*b as f32 - *a as f32) * k; }
    }
    /// One point between four pixels.
    fn one(&self, u: f32, v: f32) -> [f32; 3] {
        let (u, v) = (u.clamp(0., (self.w - 1) as f32), v.clamp(0., (self.h - 1) as f32));
        let (x, y) = (u as usize, v as usize);
        let (a, b, right) = (u.fract(), v.fract(), if x + 1 < self.w { 3 } else { 0 });
        let (p, q) = (&self.px[(y * self.w + x) * 3..], &self.px[((y + 1).min(self.h - 1) * self.w + x) * 3..]);
        [0, 1, 2].map(|c| {
            let (up, low) = (p[c] as f32 + (p[c + right] as f32 - p[c] as f32) * a, q[c] as f32 + (q[c + right] as f32 - q[c] as f32) * a);
            up + (low - up) * b
        })
    }
}
/// Where in a row of `from` pixels `count` new ones lie, `k` from one to the next: the byte of the pixel before each, and how near it is to the
/// one after that. There always is one after it.
fn steps(from: usize, count: usize, start: f32, k: f32) -> Vec<(usize, f32)> {
    (0..count).map(|i| {
        let u = (start + i as f32 * k).clamp(0., (from - 1) as f32);
        let at = (u as usize).min(from - 2);
        (at * 3, u - at as f32)
    }).collect()
}
/// Three boxes after each other, as the browser blurs, over one line of a picture. `n`: how wide one is. Beyond the ends there is nothing.
fn boxes(line: &[u8], n: usize, mut put: impl FnMut(usize, [u8; 3])) {
    let last = n | 1;
    let late = (2 * n + last - 3) / 2;
    let one = ((1u64 << 32) as f64 / (n * n * last) as f64).round() as u64;
    let (mut a, mut b, mut c) = ([[0u32; 3]; 32], [[0u32; 3]; 32], [[0u32; 3]; 32]);
    let (mut s, mut t, mut u) = ([0u32; 3], [0u32; 3], [0u32; 3]);
    let (mut i, mut j) = (0, 0);
    for (x, v) in line.as_chunks::<3>().0.iter().chain(std::iter::repeat_n(&[0u8; 3], late)).enumerate() {
        let (a, b, c) = (&mut a[i & 31], &mut b[i & 31], &mut c[j & 31]);
        for k in 0..3 {
            s[k] = s[k] + v[k] as u32 - a[k]; a[k] = v[k] as u32;
            t[k] = t[k] + s[k] - b[k]; b[k] = s[k];
            u[k] = u[k] + t[k] - c[k]; c[k] = t[k];
        }
        i += 1; if i == n { i = 0; }
        j += 1; if j == last { j = 0; }
        if x >= late { put(x - late, u.map(|u| ((u as u64 * one + (1 << 31)) >> 32).min(255) as u8)); }
    }
}
/// A picture made as small as `w` x `h` and blurred by `px`. It is first laid down a bit larger, so its own edge never fades to nothing.
fn blurred(from: &Small, w: usize, h: usize, px: f32) -> Small {
    let (kx, ky) = (from.w as f32 / w as f32, from.h as f32 / h as f32);
    let across = steps(from.w, w, 0.5 * kx - 0.5, kx);
    let (mut own, mut line) = (vec![0u8; w * h * 3], vec![0f32; from.w * 3]);
    for (y, row) in own.chunks_exact_mut(w * 3).enumerate() {
        from.row((y as f32 + 0.5) * ky - 0.5, &mut line);
        for (o, &(i, k)) in row.as_chunks_mut::<3>().0.iter_mut().zip(&across) {
            let p = &line[i..i + 6];
            for c in 0..3 { o[c] = (p[c] + (p[c + 3] - p[c]) * k + 0.5) as u8; }
        }
    }
    // As Skia finds the width of its boxes.
    let n = ((px as f64 * 3. * std::f64::consts::TAU.sqrt() / 4. + 0.5) as usize).clamp(1, 31);
    // Once along the rows, lying down turned, and once more along what were the columns.
    let mut turned = vec![0u8; own.len()];
    for (y, row) in own.chunks_exact(w * 3).enumerate() { boxes(row, n, |x, v| turned[(x * h + y) * 3..][..3].copy_from_slice(&v)); }
    for (x, row) in turned.chunks_exact(h * 3).enumerate() { boxes(row, n, |y, v| own[(y * w + x) * 3..][..3].copy_from_slice(&v)); }
    drop(turned);
    // Near the edge the blur has let nothing in: there the larger picture comes through.
    let edge = |len: usize| { let mut a = vec![0u8; len]; boxes(&vec![255; len * 3], n, |i, v| a[i] = v[0]); a };
    let (ax, ay, more) = (edge(w), edge(h), px);
    let (kx, ky) = (from.w as f32 / (w as f32 + 2. * more), from.h as f32 / (h as f32 + 2. * more));
    for y in 0..h {
        for x in 0..w {
            if ax[x] == 255 && ay[y] == 255 { continue; }
            let left = 1. - ax[x] as f32 * ay[y] as f32 / 65025.;
            let under = from.one((x as f32 + 0.5 + more) * kx - 0.5, (y as f32 + 0.5 + more) * ky - 0.5);
            let o = &mut own[(y * w + x) * 3..][..3];
            for c in 0..3 { o[c] = (o[c] as f32 + under[c] * left + 0.5).min(255.) as u8; }
        }
    }
    Small { w, h, px: own }
}

/// Math.round of JavaScript.
fn near(v: f32) -> i32 { (v + 0.5).floor() as i32 }

impl Ground {
    fn new(from: Small, map: R, screen: bool, soft: f32) -> Option<Ground> {
        if from.w < 2 || from.h < 2 || map.w <= 0. || map.h <= 0. { return None; }
        let (w, h) = (near(map.w / 3.).clamp(8, 4096) as usize, near(map.h / 3.).clamp(8, 4096) as usize);
        // One that is hardly soft needs a larger picture, and has no use for a clearer one at its rim.
        if soft < 9. { return Some(Ground { soft: blurred(&from, w * 2, h * 2, soft * 2. / 3.), clear: Small { w: 2, h: 2, px: vec![0; 12] }, map, screen }); }
        let (soft, clear) = std::thread::scope(|s| {
            let soft = s.spawn(|| blurred(&from, w, h, soft / 3.));
            let clear = blurred(&from, w * 2, h * 2, 2.);
            (soft.join(), clear)
        });
        Some(Ground { soft: soft.ok()?, clear, map, screen })
    }
    pub fn from_image(i: &Image, map: R) -> Option<Ground> { Ground::soft_image(i, map, SOFT) }
    pub fn soft_image(i: &Image, map: R, soft: f32) -> Option<Ground> {
        Ground::new(Small { w: i.w() as usize, h: i.h() as usize, px: i.bits().as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect() }, map, i.is_of_screen(), soft)
    }
    /// The file that backdrop.rs keeps: 24 bits, the lowest line first.
    pub fn from_bmp(file: &[u8], map: R, soft: f32) -> Option<Ground> {
        let n = |at: usize| Some(i32::from_le_bytes(file.get(at..at + 4)?.try_into().ok()?));
        let (from, w, h) = (n(10)? as usize, n(18)?, n(22)?);
        if !file.starts_with(b"BM") || file.get(28..30)? != [24, 0] || w < 1 || h < 1 { return None; }
        let (w, h) = (w as usize, h as usize);
        let stride = (w * 3 + 3) & !3;
        let mut px = Vec::with_capacity(w * h * 3);
        for line in file.get(from..from + stride * h)?.chunks_exact(stride).rev() { px.extend_from_slice(&line[..w * 3]); }
        Ground::new(Small { w, h, px }, map, true, soft)
    }
    /// The picture that `backdrop::take` has just taken. `left`, `top`: where the sheet lies in the window that was named there, css px.
    pub fn of(app: &AppHandle, g: &backdrop::Glass, left: f64, top: f64) -> Option<Ground> { Ground::soft_of(app, g, left, top, SOFT) }
    pub fn soft_of(app: &AppHandle, g: &backdrop::Glass, left: f64, top: f64, soft: f32) -> Option<Ground> {
        let file: Arc<Vec<u8>> = backdrop::picture(app, g.v)?;
        Ground::from_bmp(&file, R::new((g.x - left) as f32, (g.y - top) as f32, g.w as f32, g.h as f32), soft)
    }
    /// What is made of this has the same colours: those of the screen, or sRGB.
    fn kind(&self, i: Image) -> Image { if self.screen { i.of_screen() } else { i } }
    /// The sheet lies elsewhere now, by so much, over the same picture.
    pub fn moved(&mut self, x: f32, y: f32) { self.map = self.map.moved(-x, -y); }

    /// Only what lies under the sheet decides.
    fn sample(&self, r: R) -> Vec<Rgb> {
        let (s, m) = (&self.soft, &self.map);
        let (kx, ky) = (s.w as f32 / m.w, s.h as f32 / m.h);
        let (w, h) = (near(r.w * kx).max(1) as usize, near(r.h * ky).max(1) as usize);
        let (l, t) = (near((r.x - m.x) * kx).max(0) as usize, near((r.y - m.y) * ky).max(0) as usize);
        let step = (((w * h) as f64 / 500.).sqrt() as usize).max(1);
        let mut out = Vec::with_capacity(700);
        for y in (0..h).step_by(step) { for x in (0..w).step_by(step) {
            if t + y >= s.h || l + x >= s.w { continue; }
            let p = &s.px[((t + y) * s.w + l + x) * 3..][..3];
            out.push([p[2] as f64, p[1] as f64, p[0] as f64]);
        } }
        out
    }
    /// The tint of a sheet that lies there, css px as `map` counts.
    pub fn tint(&self, r: R, wish: &Wish, sort: &Sort) -> Tint { solve(&self.sample(r), wish, sort) }
    /// That of a plain pane, as clear as the name allows that stands somewhere in `line`.
    pub fn clear_tint(&self, line: R, wish: &Wish) -> Tint { clear(&self.sample(line), wish) }
}

// ---------- the lens ----------
/// What the rim does at one place: how far the picture is bent, how much of it is the clear one, how much less tint there is, how much light
/// falls on it, and how much of the sheet and of its trace of grey there is at all.
#[derive(Clone, Copy, Default)]
struct Rim { x: f32, y: f32, clear: f32, less: f32, light: f32, there: f32, grey: f32 }

/// Where the four corners of a box are, and how round.
#[derive(Clone, Copy)]
struct Shape { cx: f32, cy: f32, hw: f32, hh: f32, r: f32 }
impl Shape {
    fn new(r: R, radius: f32) -> Shape { Shape { cx: r.x + r.w / 2., cy: r.y + r.h / 2., hw: r.w / 2., hh: r.h / 2., r: radius.min(r.w / 2.).min(r.h / 2.).max(0.) } }
    /// How far beside a corner piece: less than nothing in both means that no corner is near.
    fn past(&self, x: f32, y: f32) -> (f32, f32) { ((x - self.cx).abs() - self.hw + self.r, (y - self.cy).abs() - self.hh + self.r) }
    /// How far outside of the edge.
    fn out(&self, x: f32, y: f32) -> f32 {
        let (x, y) = self.past(x, y);
        let (px, py) = (x.max(0.), y.max(0.));
        (px * px + py * py).sqrt() + x.max(y).min(0.) - self.r
    }
}
fn smooth(from: f32, to: f32, v: f32) -> f32 { let t = ((v - from) / (to - from)).clamp(0., 1.); t * t * (3. - 2. * t) }

struct Lens<'a> { g: &'a Ground, r: R, k: f32, wide: usize, high: usize, edge: Shape, inner: Shape, deep: f32, shine: f32, dark: bool, tint: [f32; 3], alpha: f32, lively: f32, cap: f32, trace: f32, thin: bool }
/// The thin line of light around a plain pane: over a dark window 25 of 255, over white it is hardly there.
const LINE: f32 = 0.14;

impl Lens<'_> {
    fn rim(&self, x: f32, y: f32) -> Rim {
        let e = &self.edge;
        let d = -e.out(x, y);
        let there = (d * self.k + 0.5).clamp(0., 1.);
        if there <= 0. { return Rim::default(); }
        let (gx, gy) = (e.out(x + 0.6, y) - e.out(x - 0.6, y) + 1e-5, e.out(x, y + 0.6) - e.out(x, y - 0.6) + 1e-5);
        let long = (gx * gx + gy * gy).sqrt();
        let (ox, oy) = (gx / long, gy / long);
        let rim = (1. - d / self.deep).clamp(0., 1.);
        let bend = rim * rim * rim;
        if self.thin { // bent a little at the very edge, and the same line all around
            let far = bend * self.deep * 1.2;
            return Rim { x: ox * far, y: oy * far, there, grey: (1. - smooth(0.2, 1.15, (d - 0.6).abs())) * LINE, ..Rim::default() };
        }
        // Light falls from above, a little from the left; the lower edge catches what comes through. Hardly any at the sides.
        let side = ox * -0.28 + oy * -0.96;
        let line = 1. - smooth(0.2, 1.15, (d - 0.6).abs());
        let glow = 1. - smooth(0., 8., d);
        let hit = 0.07 + 0.93 * side.max(0.).powf(1.4) + 0.66 * (-side).max(0.).powi(2);
        let mut light = (line * hit * if self.dark { 0.24 } else { 0.18 } + glow * glow * hit * 0.05) * self.shine;
        if !self.dark { light -= glow * glow * (1. - side.max(0.)) * 0.035; }
        let grey = if self.trace > 0. { (0.5 - self.inner.out(x, y) * self.k).clamp(0., 1.) * self.trace } else { 0. };
        Rim { x: ox * bend * self.deep * 2.3, y: oy * bend * self.deep * 2.3, clear: bend * 0.75, less: bend * 0.45, light, there, grey }
    }
    /// The colours a bit stronger, then the tint: of a whole row of the picture at once, since neither cares whether it comes before the enlarging.
    fn dye(&self, p: [f32; 3], tint: f32) -> [f32; 3] {
        let g = 0.299 * p[2] + 0.587 * p[1] + 0.114 * p[0];
        [0, 1, 2].map(|c| { let v = g + (p[c] - g) * self.lively; v + (self.tint[c] - v) * tint })
    }
    /// Held under the light that white words allow, softly and with its colour: dark places stay as they are.
    fn held(&self, p: [f32; 3]) -> [f32; 3] {
        let q = p.map(|v| (v / 255.).max(0.));
        let t = (q[2].powf(2.2) * 0.2126 + q[1].powf(2.2) * 0.7152 + q[0].powf(2.2) * 0.0722) / self.cap;
        let k = (1. + t * t * t).powf(-0.1515) * 255.;
        q.map(|v| v * k)
    }
    fn put(&self, o: &mut [u8], c: [f32; 3], r: &Rim) {
        let (light, white) = (r.light * 255., if self.dark || self.thin { 255. } else { 0. });
        for i in 0..3 {
            let v = (c[i] + light).clamp(0., 255.);
            o[i] = ((v + (white - v) * r.grey) * r.there + 0.5) as u8;
        }
        o[3] = (r.there * 255. + 0.5) as u8;
    }
    /// How far from the side a row begins to be further than `far` from every edge, `y` from the upper or lower one. Round corners reach in deeper.
    fn within(&self, far: f32, y: f32) -> f32 {
        let r = self.edge.r;
        if y >= r || far >= r { return far; }
        r - ((r - far).powi(2) - (r - y).powi(2)).max(0.).sqrt()
    }
    /// The rows from `first` on.
    fn rows(&self, first: usize, bits: &mut [u8]) {
        let (soft, clear, m, r) = (&self.g.soft, &self.g.clear, self.g.map, self.r);
        let across = |s: &Small| { let k = s.w as f32 / m.w; steps(s.w, self.wide, (0.5 / self.k + r.x - m.x) * k - 0.5, k / self.k) };
        let (soft_x, clear_x) = (across(soft), across(clear));
        let (mut a, mut b) = (vec![0f32; soft.w * 3], vec![0f32; clear.w * 3]);
        // Nothing of the rim is left so far inside.
        let far = self.deep.max(8.) + 1.;
        let low = (r.h * self.k - self.high as f32 + 0.5) / self.k;
        let plain = Rim { there: 1., grey: self.trace, ..Rim::default() };
        // At the left and the right edge, where no corner is near, every row is the same.
        let sides: Vec<Rim> = (0..self.wide).map(|i| { let x = (i as f32 + 0.5) / self.k; if x < far || x > r.w - far { self.rim(r.x + x, self.edge.cy) } else { plain } }).collect();
        for (j, line) in bits.chunks_exact_mut(self.wide * 4).enumerate() {
            let y = r.y + (first + j) as f32 / self.k + low;
            let inside = y - r.y > far && r.y + r.h - y > far;
            // From where to where the row is one thing: the plain glass of the middle, or a stripe along the upper or the lower edge.
            let (_, py) = self.edge.past(self.edge.cx, y);
            let from = if inside { self.within(far, (y - r.y).min(r.y + r.h - y)) } else { self.edge.r - py.min(0.) + 2.2 };
            let from = ((from * self.k).ceil() as usize).min(self.wide);
            let to = self.wide.saturating_sub(from).max(from);
            let flat = if inside { plain } else { self.rim(self.edge.cx, y) };
            if to > from {
                let v = |s: &Small| (y - flat.y - m.y) / m.h * s.h as f32 - 0.5;
                let (tint, rest) = (self.alpha * (1. - flat.less), 1. - flat.clear);
                soft.row(v(soft), &mut a);
                for p in a.as_chunks_mut::<3>().0 {
                    let mut c = self.dye(*p, tint);
                    if self.cap > 0. && flat.clear == 0. { c = self.held(c); }
                    *p = c.map(|v| v * rest);
                }
                let middle = |x: usize| { let (i, k) = soft_x[x]; let p = &a[i..i + 6]; [p[0] + (p[3] - p[0]) * k, p[1] + (p[4] - p[1]) * k, p[2] + (p[5] - p[2]) * k] };
                let out = line[from * 4..to * 4].as_chunks_mut::<4>().0.iter_mut().zip(from..);
                if flat.clear == 0. {
                    for (o, x) in out { self.put(o, middle(x), &flat); }
                } else {
                    clear.row(v(clear), &mut b);
                    for p in b.as_chunks_mut::<3>().0 { *p = self.dye(*p, tint).map(|v| v * flat.clear); }
                    for (o, x) in out {
                        let (s, (i, k)) = (middle(x), clear_x[x]);
                        let p = &b[i..i + 6];
                        let mut c = [s[0] + p[0] + (p[3] - p[0]) * k, s[1] + p[1] + (p[4] - p[1]) * k, s[2] + p[2] + (p[5] - p[2]) * k];
                        if self.cap > 0. { c = self.held(c); }
                        self.put(o, c, &flat);
                    }
                }
            }
            for x in (0..from).chain(to..self.wide) {
                let px = r.x + (x as f32 + 0.5) / self.k;
                let (qx, qy) = self.edge.past(px, y);
                let rim = if qy <= qx.min(0.) - 2.2 { sides[x] } else { self.rim(px, y) };
                if rim.there <= 0. { continue; }
                let (u, v) = ((px - rim.x - m.x) / m.w, (y - rim.y - m.y) / m.h);
                let s = soft.one(u * soft.w as f32 - 0.5, v * soft.h as f32 - 0.5);
                let t = if rim.clear > 0. { clear.one(u * clear.w as f32 - 0.5, v * clear.h as f32 - 0.5) } else { s };
                let mut c = self.dye([0, 1, 2].map(|c| s[c] + (t[c] - s[c]) * rim.clear), self.alpha * (1. - rim.less));
                if self.cap > 0. { c = self.held(c); }
                self.put(&mut line[x * 4..x * 4 + 4], c, &rim);
            }
        }
    }
}

/// One piece of glass that lies at `r` (css px as the map of the ground counts), `scale` pixels for one css px.
pub fn lens(g: &Ground, r: R, radius: f32, scale: f32, t: &Tint, sort: &Sort) -> Image {
    let n = |v: f32| near(v * scale).clamp(1, 16384) as usize;
    let (wide, high) = (n(r.w), n(r.h));
    let capped = sort.cap > 0. && t.dark;
    let small = r.w.min(r.h);
    let l = Lens {
        g, r, k: scale, wide, high, edge: Shape::new(r, radius), inner: Shape::new(r.inset(1.), radius), deep: if t.thin { 10. } else { (small * 0.32).min(20.) },
        shine: 1. - 0.5 * smooth(150., 260., small), // a large sheet shines less
        dark: t.dark, tint: [2, 1, 0].map(|i| t.colour[i] as f32), alpha: t.alpha as f32, lively: t.lively as f32,
        cap: if capped { sort.cap as f32 } else { 0. }, trace: if t.dark { sort.trace.0 } else { sort.trace.1 }, thin: t.thin,
    };
    let mut bits = vec![0u8; wide * high * 4];
    // Three at once: each a part of the rows. A small one is done before a second thread has begun.
    let part = if wide * high < 60_000 { high } else { high.div_ceil(3) };
    std::thread::scope(|s| {
        let mut parts = bits.chunks_mut(part * wide * 4).enumerate();
        let first = parts.next();
        for (i, p) in parts { let l = &l; s.spawn(move || l.rows(i * part, p)); }
        if let Some((_, p)) = first { l.rows(0, p); }
    });
    g.kind(Image::from_bgra(wide as u32, high as u32, bits))
}

// ---------- a sheet ----------
/// The ground of a sheet. Without a picture it is opaque.
#[derive(Clone)]
pub struct Pane { pub glass: Option<Image>, pub tint: Tint }
impl Pane {
    pub fn dark(&self) -> bool { self.tint.dark }
    /// The colour of the words, `--ink`.
    pub fn ink(&self) -> Colour { if self.tint.dark { Colour::WHITE } else { Colour::hex(0x15141a) } }
}

/// The glass of a sheet of `w` x `h` css px whose upper left corner is where the map of the ground counts from.
pub fn pane(g: Option<&Ground>, w: f32, h: f32, radius: f32, scale: f32, sort: &Sort, wish: &Wish) -> Pane { pane_at(g, R::new(0., 0., w, h), radius, scale, sort, wish) }
/// The same for a sheet that lies elsewhere over the picture.
pub fn pane_at(g: Option<&Ground>, r: R, radius: f32, scale: f32, sort: &Sort, wish: &Wish) -> Pane {
    match g {
        Some(g) => { let tint = g.tint(r, wish, sort); Pane { glass: (wish.skin != Skin::Solid).then(|| lens(g, r, radius, scale, &tint, sort)), tint } }
        None => Pane { glass: None, tint: solve(&[], &Wish { skin: Skin::Solid, ..*wish }, sort) },
    }
}

/// Draws the sheet: its shade, and glass or an opaque ground with a line around it (`.sheet` in ui/kit.css).
pub fn lay(c: &mut Canvas, r: R, radius: f32, p: &Pane) {
    let (dark, black) = (p.dark(), Colour::BLACK);
    c.save();
    c.crisp(true);
    c.shadow(r, radius, 6., 1., black.a(if dark { 0.2 } else { 0.1 }));
    c.shadow_spread(r, radius, 30., 10., -4., black.a(if dark { 0.42 } else { 0.26 }));
    match &p.glass {
        Some(i) => c.image(i, r, 1.),
        None => {
            c.fill(r, radius, if dark { Colour::hex(0x1e1e1e) } else { Colour::WHITE });
            c.stroke(r, radius, 1., if dark { Colour::WHITE.a(0.14) } else { black.a(0.1) });
        }
    }
    c.restore();
}

/// The plain pane of the app switcher at `r`; the names stand in `line`. Without a picture opaque, as every sheet.
pub fn clear_pane(g: Option<&Ground>, r: R, line: R, radius: f32, scale: f32, wish: &Wish) -> Pane {
    let tint = g.map_or_else(|| clear(&[], &Wish { skin: Skin::Solid, ..*wish }), |g| g.clear_tint(line, wish));
    Pane { glass: g.filter(|_| wish.skin != Skin::Solid).map(|g| lens(g, r, radius, scale, &tint, &Sort::default())), tint }
}
/// How dense a veil (black behind white words, white behind black ones) makes this piece of a picture good for them: 4.5:1 for all but the worst
/// hundredth of it. 0: it is good as it is.
pub fn veil(i: &Image, x: u32, y: u32, w: u32, h: u32, dark: bool) -> f32 {
    let (ink, veil) = if dark { (WHITE, [0.; 3]) } else { (INK, WHITE) };
    let mut all: Vec<(f64, Rgb)> = (y..(y + h).min(i.h())).flat_map(|y| (x..(x + w).min(i.w())).map(move |x| (x, y))).map(|(x, y)| {
        let p = i.pixel(x, y);
        let c = [p[0] as f64, p[1] as f64, p[2] as f64];
        (contrast(c, ink), c)
    }).collect();
    if all.is_empty() { return 0.; }
    let at = all.len() / 100;
    let worst = all.select_nth_unstable_by(at, |a, b| a.0.total_cmp(&b.0)).1.1;
    (0..=50).map(|k| k as f64 / 50.).find(|k| contrast(mix(worst, veil, *k), ink) >= if *k > 0. { TARGET + 0.15 } else { TARGET - 0.05 }).unwrap_or(1.) as f32
}

// ---------- for menus ----------
/// What the whole monitor shows now, blurred, for `vt_draw::menu::Style::behind`.
pub struct Behind { ground: Ground, scale: f64, corner: (i32, i32) }
/// Takes the picture: 20 to 40 ms, on a worker thread, before the menu is there. None: the menu is opaque (`solid`).
pub fn behind(app: &AppHandle, wish: &Wish) -> Option<Behind> {
    if wish.skin == Skin::Solid { return None; }
    let (m, k) = *lock(&app.state::<AppState>().monitor);
    const LABEL: &str = "behind a menu";
    let shot = backdrop::take(app, LABEL, m, m, k)?;
    let ground = Ground::of(app, &shot, 0., 0.);
    backdrop::drop_shot(app, LABEL);
    Some(Behind { ground: ground?, scale: k, corner: (m.x, m.y) })
}
impl Behind {
    pub fn picture(&self) -> Image {
        let s = &self.ground.soft;
        self.ground.kind(Image::from_bgra(s.w as u32, s.h as u32, s.px.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect()))
    }
    /// Whether words on glass at this place of the screen (physical px) have to be white: `Style::dark`. About where the menu will be.
    pub fn dark(&self, place: Rect, wish: &Wish) -> bool {
        let css = |n: i32| (n as f64 / self.scale) as f32;
        let r = R::new(css(place.x - self.corner.0), css(place.y - self.corner.1), css(place.w), css(place.h));
        self.ground.tint(r, wish, &Sort { cover: 0.12, ..Sort::default() }).dark
    }
}
/// All that a menu of the kit wants to know, for one that opens about at `place` (physical px of the screen). Takes the picture of what lies
/// behind: 20 to 40 ms, so on a worker thread, before anything of the menu shows.
pub fn menu_style(app: &AppHandle, place: Rect) -> vt_draw::menu::Style {
    let (wish, accent) = (Wish::of(app), lit(app));
    match behind(app, &wish) {
        Some(b) => vt_draw::menu::Style { dark: b.dark(place, &wish), solid: false, accent, behind: Some(b.picture()) },
        None => vt_draw::menu::Style { dark: wish.dark.unwrap_or(wish.usual), solid: true, accent, behind: None },
    }
}
/// The accent as chosen (`--tint`), red, green, blue.
pub fn accent(app: &AppHandle) -> [u8; 3] {
    let st = app.state::<AppState>();
    let chosen = lock(&st.settings).accent.clone();
    let hex = chosen.strip_prefix('#').filter(|h| h.len() == 6).and_then(|h| u32::from_str_radix(h, 16).ok());
    hex.map_or_else(|| lock(&st.look).accent, |v| [(v >> 16) as u8, (v >> 8) as u8, v as u8])
}
/// The accent, dark enough for white words (`--lit`).
pub fn lit(app: &AppHandle) -> Colour { let [r, g, b] = readable(accent(app)); Colour::rgb(r, g, b) }
/// Darker until white text on it reaches 4.5:1. `readable` in ui/bridge.js.
fn readable(rgb: [u8; 3]) -> [u8; 3] {
    let mut k = 1.;
    loop {
        let c = rgb.map(|v| (v as f64 * k).round() as u8);
        if 1.05 / (lum(c.map(f64::from)) + 0.05) >= 4.55 || k < 0.05 { return c; }
        k -= 0.03;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    const WISH: Wish = Wish { dark: None, skin: Skin::Glass, usual: true, amount: 0.5 };
    /// Coloured stripes and squares with hard edges, as windows are.
    fn busy(w: u32, h: u32) -> Image {
        let rgba: Vec<u8> = (0..w * h).flat_map(|i| {
            let (x, y) = (i % w, i / w);
            if (x / 40 + y / 30) % 2 == 0 { [(x * 7) as u8, (y * 11) as u8, 90, 255] } else { [240, 240, (x / 3) as u8, 255] }
        }).collect();
        Image::from_rgba(w, h, &rgba)
    }
    fn even(v: u8) -> Image { Image::from_rgba(60, 40, &[v, v, v, 255].repeat(60 * 40)) }
    fn around(w: f32, h: f32) -> R { R::new(-48., -48., w + 96., h + 96.) }

    #[test]
    fn as_clear_as_the_words_allow() {
        let on = |v: f64, w: &Wish| solve(&[[v; 3]; 100], w, &Sort::default());
        let (white, black) = (on(255., &WISH), on(10., &WISH));
        assert!(!white.dark && white.white && (white.alpha - 0.34).abs() < 1e-9 && black.dark && !black.white && (black.alpha - 0.3).abs() < 1e-9);
        // Forced to white words over white: as dense as it takes, and they can be read.
        let forced = on(255., &Wish { dark: Some(true), ..WISH });
        assert!(forced.dark && forced.alpha > 0.6);
        let ground = mix(mix([255.; 3], forced.colour, forced.alpha), WHITE, 0.13);
        assert!(contrast(mix(ground, WHITE, 0.82), ground) >= TARGET);
        assert_eq!((on(255., &Wish { skin: Skin::Solid, ..WISH }).alpha, on(255., &Wish { skin: Skin::Smoke, ..WISH }).alpha), (1., 0.74));
        assert!(on(10., &Wish { amount: 0., ..WISH }).alpha < on(10., &Wish { amount: 1., ..WISH }).alpha);
        // Nothing is known of what lies behind: as the desktop is.
        assert!(solve(&[], &WISH, &Sort::default()).dark && !solve(&[], &Wish { usual: false, ..WISH }, &Sort::default()).dark);
        assert!((lum([255.; 3]) - 1.).abs() < 1e-9 && (contrast(WHITE, [0.; 3]) - 21.).abs() < 1e-6);
    }

    #[test]
    fn white_words_can_be_read_on_the_accent() {
        // What `readable` of ui/bridge.js gives for them.
        for (chosen, lit) in [([0x34, 0x78, 0xf6], [47, 109, 224]), ([255, 214, 0], [133, 111, 0]), ([150, 122, 240], [123, 100, 197])] { assert_eq!(readable(chosen), lit); }
        assert_eq!(readable([20, 20, 90]), [20, 20, 90], "dark enough as it is");
        assert!(contrast(readable([255, 214, 0]).map(f64::from), WHITE) >= 4.5);
    }

    #[test]
    fn an_even_ground_gives_an_even_middle_and_empty_corners() {
        let g = Ground::from_image(&even(100), around(200., 90.)).unwrap();
        assert!(g.soft.px.iter().chain(&g.clear.px).all(|v| v.abs_diff(100) <= 1), "the edge of the picture does not fade");
        let i = pane(Some(&g), 200., 90., 22., 1.5, &Sort::default(), &WISH).glass.unwrap();
        assert_eq!((i.w(), i.h()), (300, 135));
        let middle = i.pixel(150, 60);
        for x in 60..240 { for y in 45..90 { assert_eq!(i.pixel(x, y), middle, "{x} {y}"); } }
        for (x, y) in [(0, 0), (299, 0), (0, 134), (299, 134)] { assert_eq!(i.pixel(x, y)[3], 0); }
        // The light at the upper edge, less at the lower one, hardly any at the sides.
        let edge = |x, y| i.pixel(x, y)[0] as i32 - middle[0] as i32;
        assert!(edge(150, 0) > edge(150, 134) && edge(150, 134) > edge(0, 67) && edge(0, 67) >= 0, "{} {} {}", edge(150, 0), edge(150, 134), edge(0, 67));
    }

    #[test]
    fn the_same_whichever_way_it_is_reckoned() {
        // The stripes, the sides and the middle are short cuts: each pixel has to be what the long way gives.
        let g = Ground::from_image(&busy(300, 200), around(200., 100.)).unwrap();
        for (radius, cap, trace) in [(12., 0., 0.), (50., 0., 0.1), (28., 0.18, 0.)] {
            let (r, sort) = (R::new(0., 0., 200., 100.), Sort { cap, trace: (trace, trace), ..Sort::default() });
            let t = g.tint(r, &Wish { dark: Some(true), ..WISH }, &sort);
            let i = lens(&g, r, radius, 1.5, &t, &sort);
            let l = Lens {
                g: &g, r, k: 1.5, wide: 300, high: 150, edge: Shape::new(r, radius), inner: Shape::new(r.inset(1.), radius), deep: 20., shine: 1., dark: true,
                tint: [2, 1, 0].map(|i| t.colour[i] as f32), alpha: t.alpha as f32, lively: if cap > 0. { 1.12 } else { 1.25 }, cap: cap as f32, trace, thin: false,
            };
            for y in 0..150 { for x in 0..300 {
                let (px, py) = ((x as f32 + 0.5) / 1.5, (y as f32 + 0.5) / 1.5);
                let rim = l.rim(px, py);
                let at = |s: &Small| s.one((px - rim.x + 48.) / 296. * s.w as f32 - 0.5, (py - rim.y + 48.) / 196. * s.h as f32 - 0.5);
                let (s, c) = (at(&g.soft), at(&g.clear));
                let mut v = l.dye([0, 1, 2].map(|i| s[i] + (c[i] - s[i]) * rim.clear), l.alpha * (1. - rim.less));
                if cap > 0. { v = l.held(v); }
                let mut o = [0u8; 4];
                l.put(&mut o, v, &rim);
                let ours = &i.bits()[((y * 300 + x) * 4) as usize..][..4];
                // With a cap the middle is held before it is enlarged: a little off between two very different points.
                let most = if cap > 0. { 3 } else { 1 };
                assert!(o.iter().zip(ours).all(|(a, b)| a.abs_diff(*b) <= most), "{radius} at {x} {y}: {o:?} {ours:?}");
            } }
        }
    }

    /// The pane of the app switcher over what lay behind that of the Mac: its colours, and how soft an edge gets.
    #[test]
    fn a_clear_pane_is_that_of_the_mac() {
        let light = Wish { dark: Some(false), ..WISH };
        let (r, line) = (R::new(0., 0., 300., 90.), R::new(0., 70., 300., 20.));
        let over = |c: [u8; 3], w: &Wish| {
            let i = Image::from_rgba(297, 139, &[c[0], c[1], c[2], 255].repeat(297 * 139));
            clear_pane(Ground::soft_image(&i, around(300., 90.), 2.).as_ref(), r, line, 28., 1.5, w)
        };
        for (behind, mac) in [([255, 255, 255], [229, 229, 229]), ([44, 50, 61], [70, 76, 90]), ([132, 201, 241], [113, 196, 246])] {
            // Of the light window only a part was dark: there it stays as clear as over white.
            let p = lens(&Ground::soft_image(&Image::from_rgba(60, 40, &[behind[0], behind[1], behind[2], 255].repeat(2400)), around(300., 90.), 2.).unwrap(), r, 28., 1.5, &over([255; 3], &light).tint, &Sort::default()).pixel(225, 60);
            assert!(p.iter().zip(mac).all(|(a, b)| a.abs_diff(b) <= 4), "{behind:?}: {p:?}, on the Mac {mac:?}");
        }
        // An edge from black to white: 5.2 css px from a tenth to nine tenths on the Mac.
        let edge = Image::from_rgba(297, 139, &(0..297 * 139).flat_map(|i| if i % 297 < 148 { [0, 0, 0, 255] } else { [255; 4] }).collect::<Vec<u8>>());
        let p = clear_pane(Ground::soft_image(&edge, around(300., 90.), 2.).as_ref(), r, line, 28., 1.5, &light).glass.unwrap();
        let (lo, hi) = (p.pixel(30, 60)[0] as f32, p.pixel(420, 60)[0] as f32);
        let wide = (0..450).filter(|x| { let v = (p.pixel(*x, 60)[0] as f32 - lo) / (hi - lo); (0.1..0.9).contains(&v) }).count() as f32 / 1.5;
        assert!((4.5..7.).contains(&wide), "{wide} css px");
        // Light or dark by what lies behind, and always good for the name; a line of light around it over a dark window.
        let auto = Wish { usual: false, ..WISH };
        let (white, black) = (over([255; 3], &auto), over([8; 3], &auto));
        assert!(!white.dark() && black.dark());
        let i = black.glass.unwrap();
        assert!(i.pixel(225, 0)[0].max(i.pixel(225, 1)[0]) >= i.pixel(225, 60)[0] + 15 && i.pixel(225, 134)[0].max(i.pixel(225, 133)[0]) >= i.pixel(225, 60)[0] + 15);
        for w in [Wish { dark: Some(true), ..WISH }, light, auto] { for v in [0, 60, 128, 200, 255] {
            let p = over([v; 3], &w);
            assert_eq!(veil(p.glass.as_ref().unwrap(), 60, 105, 200, 24, p.dark()), 0., "{v} {w:?}");
        } }
        let more = |amount| over([20; 3], &Wish { dark: Some(true), amount, ..WISH }).tint.alpha;
        assert!(more(0.) < more(0.5) && more(0.5) < more(1.), "the slider of the settings");
    }

    #[test]
    fn a_file_of_the_screen_is_read_as_it_is() {
        let i = busy(31, 17);
        let mut file = b"BM".to_vec();
        for n in [0u32, 0, 54, 40, 31, 17] { file.extend_from_slice(&n.to_le_bytes()); }
        file.extend_from_slice(&[1, 0, 24, 0]);
        file.resize(54, 0);
        for y in (0..17).rev() {
            for x in 0..31 { let p = i.pixel(x, y); file.extend_from_slice(&[p[2], p[1], p[0]]); }
            file.extend_from_slice(&[0; 3]); // 93 bytes, padded to 96
        }
        let (a, b) = (Ground::from_bmp(&file, around(60., 30.), SOFT).unwrap(), Ground::from_image(&i, around(60., 30.)).unwrap());
        assert!(a.soft.px == b.soft.px && a.clear.px == b.clear.px);
        // The glass over a copy of the screen is not converted to its colours once more; over a picture of a file it is.
        for (g, screen) in [(&a, true), (&b, false), (&Ground::from_image(&i.clone().of_screen(), around(60., 30.)).unwrap(), true)] { assert_eq!(pane(Some(g), 60., 30., 8., 1.5, &Sort::default(), &WISH).glass.unwrap().is_of_screen(), screen); }
        for broken in [&file[..200], &[][..], b"BM", b"PNG and something that is no picture at all, but long enough for a head"] { assert!(Ground::from_bmp(broken, around(60., 30.), SOFT).is_none()); }
    }

    /// Under 15 ms in a release build. The best of some: this PC does other things too.
    #[test]
    fn how_long_a_pane_takes() {
        for (w, h) in [(300., 90.), (700., 200.)] {
            let shot = busy(((w + 96.) * 0.75) as u32, ((h + 96.) * 0.75) as u32);
            let mut all: Vec<(f64, f64)> = (0..if cfg!(debug_assertions) { 2 } else { 15 }).map(|_| {
                let t = Instant::now();
                let g = Ground::from_image(&shot, around(w, h)).unwrap();
                let blur = t.elapsed().as_secs_f64() * 1000.;
                assert!(pane(Some(&g), w, h, 28., 1.5, &Sort::default(), &WISH).glass.is_some());
                (t.elapsed().as_secs_f64() * 1000., blur)
            }).collect();
            all.sort_by(|a, b| a.0.total_cmp(&b.0));
            println!("pane {w} x {h}: best {:.1} ms ({:.1} of it the blur), middle {:.1} ms", all[0].0, all[0].1, all[all.len() / 2].0);
            assert!(cfg!(debug_assertions) || all[0].0 < 15.);
        }
    }

    /// SMALL: a folder with cases.json and the pictures in web/; ours go into out/. Beside those of glass.js, see NOTES.md of "small".
    #[test]
    #[ignore = "writes pictures"]
    fn beside_the_page() {
        let dir = std::env::var("SMALL").expect("SMALL");
        let all: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(format!("{dir}/cases.json")).unwrap()).unwrap();
        for (i, c) in all.iter().enumerate() {
            let n = |v: &serde_json::Value| v.as_f64().unwrap_or(0.);
            let file = std::fs::read(format!("{dir}/web/{}.bmp", c[0].as_str().unwrap())).unwrap();
            let (w, h) = (n(&c[1]) as f32, n(&c[2]) as f32);
            let sort = Sort { bare: c[4]["bare"] == true, cover: n(&c[4]["cover"]), cap: n(&c[4]["cap"]), trace: (0., 0.) };
            let wish = Wish {
                dark: match c[5]["want"].as_str() { Some("dark") => Some(true), Some("light") => Some(false), _ => None },
                skin: if c[5]["skin"] == "smoke" { Skin::Smoke } else { Skin::Glass }, usual: c[5]["dark"] == true, amount: n(&c[6]) / 100.,
            };
            let map = if c[7].is_object() { R::new(n(&c[7]["x"]) as f32, n(&c[7]["y"]) as f32, n(&c[7]["w"]) as f32, n(&c[7]["h"]) as f32) } else { around(w, h) };
            let g = Ground::from_bmp(&file, map, SOFT).unwrap();
            let p = pane(Some(&g), w, h, n(&c[3]) as f32, 1.5, &sort, &wish);
            println!("{i} {:?} {:.2} dark {} white {}", p.tint.colour, p.tint.alpha, p.tint.dark, p.tint.white);
            p.glass.unwrap().save_png(format!("{dir}/out/ours-{i}.png")).unwrap();
        }
    }
}
