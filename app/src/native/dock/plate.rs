//! The colour of the plate and of the dots: `paint` and `marks` of ui/dock.js. The desktop itself shines through the plate, which only lays a
//! trace of grey on it; where the dots are hard to see on that wallpaper it gets a little more colour, or all dots take the other ink.
use vt_draw::{Colour, Image};

use super::geo::{round, Geo};
use crate::{native::hud::glass::contrast, settings::Skin};

type Rgb = [f64; 3];
/// Px of the screen for each sample of the wallpaper.
const PART: f64 = 8.;
const MOST_TINT: f64 = 0.74;
const MORE_TINT: f64 = 0.5;
const SOFT: f64 = 0.62;
/// Of the white below, behind the arrow of an open folder.
const TILE_WHITE: f64 = 0.25;
fn strong(dark: bool) -> f64 { if dark { 44. } else { 161. } }
/// The light plate is a quarter of a light grey; the dark one is a trace that even lightens a dark wallpaper, and darkens a bright one.
fn tint(dark: bool, mid: f64) -> (f64, f64) { if !dark { return (161., 0.26); } let k = ((mid - 80.) / 60.).clamp(0., 1.); (100. - 56. * k, 0.16 + 0.14 * k) }
/// Over a blurred window nobody knows the colours: so much of this grey that the dots are seen on white and on black.
fn frost(dark: bool) -> (f64, f64) { if dark { (44., 0.56) } else { (200., 0.55) } }
fn mix(g: Rgb, c: Rgb, a: f64) -> Rgb { [0, 1, 2].map(|i| g[i] + (c[i] - g[i]) * a) }
/// How well this ink is seen on `g`.
fn clear(dark: bool, g: Rgb, part: Option<f64>) -> f64 { contrast(mix(g, [if dark { 255. } else { 0. }; 3], part.unwrap_or(if dark { 0.94 } else { 0.92 })), g) }

/// The wallpaper behind the middle of the tiles, and behind the dots, from left to right.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Strip { middle: Vec<Rgb>, low: Vec<Rgb> }
impl Strip {
    /// The wallpaper fills the whole screen, centred, as Windows does; the bottom of the dock's room is the bottom of the screen. `screen`: css px.
    pub fn of(paper: &Image, g: &Geo, screen: (f64, f64)) -> Strip {
        let (pw, ph) = (paper.w() as f64, paper.h() as f64);
        if pw < 1. || ph < 1. || g.w <= 0. || g.low <= 0. { return Strip::default(); }
        let (sw, sh) = (screen.0.max(g.w), screen.1.max(g.h));
        let k = (sw / pw).max(sh / ph);
        let (x, y) = ((sw - pw * k) / 2., (sh - ph * k) / 2. - (sh - g.edge - 3. * g.low));
        let bits = paper.bits();
        let at = |x: i64, y: i64, c: usize| bits[((y.clamp(0, paper.h() as i64 - 1) * paper.w() as i64 + x.clamp(0, paper.w() as i64 - 1)) * 4) as usize + 2 - c] as f64;
        // Three rows, each as high as the room under the tiles: the first lies behind their middle, the last behind the dots.
        let row = |j: f64| (0..(g.w / PART).ceil().max(1.) as usize).map(|i| {
            let (u, v) = (((i as f64 + 0.5) * PART - x) / k - 0.5, ((j + 0.5) * g.low - y) / k - 0.5);
            let (x0, y0, a, b) = (u.floor() as i64, v.floor() as i64, u - u.floor(), v - v.floor());
            [0, 1, 2].map(|c| (at(x0, y0, c) * (1. - a) + at(x0 + 1, y0, c) * a) * (1. - b) + (at(x0, y0 + 1, c) * (1. - a) + at(x0 + 1, y0 + 1, c) * a) * b)
        }).collect();
        Strip { middle: row(0.), low: row(2.) }
    }
    fn behind(row: &[Rgb], x: f64) -> Option<Rgb> { row.get((round(x / PART).max(0.) as usize).min(row.len().checked_sub(1)?)).copied() }
}

/// What decides about the plate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ask { pub dark: bool, pub skin: Skin, /** the slider, 0 to 1 */ pub amount: f64, /** Windows makes glass under it */ pub frosted: bool }

/// veil: the colour on the glass; None: the plate is opaque. dot: ink of the marks. cut: of the divider. arrow: whether the arrow of the folder at that
/// place takes the other ink.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plate { pub dark: bool, pub veil: Colour, pub solid: bool, pub other: bool, pub muted: bool, pub frosted: bool }

fn rgb(c: Rgb, a: f64) -> Colour { let e = |v: f64| (round(v) / 255.) as f32; Colour { r: e(c[0]), g: e(c[1]), b: e(c[2]), a: a as f32 } }
struct Veil { least: f64, c: Rgb, deep: Rgb }
impl Veil {
    fn new(s: &Strip, g: &Geo, q: &Ask) -> Veil {
        let from = ((g.tl / PART).floor().max(0.) as usize).min(s.low.len());
        let mine = &s.low[from..((g.tr / PART).ceil().max(0.) as usize + 1).clamp(from, s.low.len())];
        let avg = [0, 1, 2].map(|c| mine.iter().map(|v| v[c]).sum::<f64>() / mine.len().max(1) as f64);
        let mid = (avg[0] + avg[1] + avg[2]) / 3.;
        let k = q.amount.clamp(0., 1.);
        let (grey, trace) = tint(q.dark, mid);
        let hue = |g: f64| avg.map(|v| (g + (v - mid) * 0.7).clamp(0., 255.));
        let a = if q.skin == Skin::Smoke { MOST_TINT } else if k < 0.5 { trace * (0.5 + k) } else { trace + (MOST_TINT - trace) * (k - 0.5) * 2. };
        Veil { least: a, c: hue(if a > trace + 0.1 { strong(q.dark) } else { grey }), deep: hue(strong(q.dark)) }
    }
    fn hue(&self, a: f64) -> Rgb { if a > self.least { self.deep } else { self.c } }
}

/// dots: the middles of the icons whose app runs.
pub fn plate(s: &Strip, g: &Geo, q: &Ask, dots: &[f64]) -> Plate {
    let ground = if q.dark { Colour::hex(0x1e1e1e) } else { Colour::WHITE };
    if q.skin == Skin::Solid { return Plate { dark: q.dark, veil: ground, solid: true, other: false, muted: false, frosted: false }; }
    let v = Veil::new(s, g, q);
    if q.frosted {
        let (g, a) = frost(q.dark); // more where the user wants more: the slider, or smoke
        return Plate { dark: q.dark, veil: rgb([g; 3], a.max(v.least)), solid: false, other: false, muted: false, frosted: true };
    }
    let under: Vec<Rgb> = dots.iter().filter_map(|x| Strip::behind(&s.low, *x)).collect();
    let unseen = |a: f64, part: Option<f64>| under.iter().filter(|c| clear(q.dark, mix(**c, v.hue(a), a), part) < 3.1).count();
    let mut a = v.least;
    while a < MORE_TINT && unseen(a, None) > 0 { a += 0.02; }
    let other = unseen(a, None) * 2 > under.len();
    if other { a = v.least; }
    // On a dark wallpaper the light dots are a little muted.
    Plate { dark: q.dark, veil: rgb(v.hue(a), a), solid: false, other, muted: q.dark && !other && unseen(a, Some(SOFT)) == 0, frosted: false }
}
/// The arrow of an open folder stands on a lighter tile than the dots, so it chooses its ink for itself: whether it takes the other one.
pub fn arrow_other(s: &Strip, p: &Plate, x: f64) -> bool {
    if p.solid || p.frosted { return false; }
    let v = [p.veil.r, p.veil.g, p.veil.b].map(|v| v as f64 * 255.);
    Strip::behind(&s.middle, x).is_some_and(|c| clear(p.dark, mix(mix(c, v, p.veil.a as f64), [255.; 3], TILE_WHITE), None) < 3.2)
}

impl Plate {
    fn ink(dark: bool) -> Colour { if dark { Colour::WHITE.a(0.94) } else { Colour::BLACK.a(0.92) } }
    pub fn dot(&self) -> Colour { if self.muted { Colour::WHITE.a(0.62) } else { Self::ink(self.dark != self.other) } }
    /// Around the dot, hardly to be seen; it keeps the dot apart from a window that happens to stand behind the plate.
    pub fn ring(&self) -> Option<Colour> { (!self.other).then(|| { let c = Self::ink(!self.dark); c.a(c.a * 0.08) }) }
    pub fn cut(&self) -> Colour { if self.dark != self.other { Colour::WHITE.a(0.3) } else { Colour::rgb(18, 24, 38).a(0.43) } }
    pub fn arrow(&self, other: bool) -> Colour { Self::ink(self.dark != other) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::dock::geo::Count;

    fn geo() -> Geo { let mut g = Geo { w: 1707., h: 760., k: 1.5, ..Geo::default() }; g.lay(Count { own: 3, pinned: 4, running: 1, right: 2 }, 54., true); g }
    fn even(c: [u8; 3]) -> Strip { Strip::of(&Image::from_rgba(40, 24, &[c[0], c[1], c[2], 255].repeat(960)), &geo(), (1707., 960.)) }
    const ASK: Ask = Ask { dark: true, skin: Skin::Glass, amount: 0.5, frosted: false };
    const DOTS: [f64; 3] = [750., 810., 870.];

    #[test]
    fn a_dark_plate_on_a_dark_wallpaper_has_quiet_light_dots() {
        let p = plate(&even([30, 34, 50]), &geo(), &ASK, &DOTS);
        assert!(p.muted && !p.other && (p.veil.a - 0.16).abs() < 1e-6, "{p:?}");
        assert_eq!(p.dot(), Colour::WHITE.a(0.62));
    }
    #[test]
    fn on_white_the_dark_plate_takes_dark_dots() {
        let p = plate(&even([250, 250, 250]), &geo(), &ASK, &DOTS);
        assert!(p.other && !p.muted && p.ring().is_none() && (p.veil.a - 0.3).abs() < 1e-6, "{p:?}");
        assert_eq!((p.dot(), p.cut()), (Colour::BLACK.a(0.92), Colour::rgb(18, 24, 38).a(0.43)));
        // Without a dot there is nothing to be seen.
        assert!(!plate(&even([250, 250, 250]), &geo(), &ASK, &[]).other);
    }
    #[test]
    fn in_between_it_gets_a_little_more_colour() {
        let p = plate(&even([235, 200, 245]), &geo(), &ASK, &DOTS);
        assert!(!p.other && p.veil.a > 0.31 && p.veil.a < 0.52, "{p:?}");
    }
    #[test]
    fn solid_smoke_and_glass_over_a_window() {
        let s = even([120, 120, 120]);
        assert!(plate(&s, &geo(), &Ask { skin: Skin::Solid, ..ASK }, &DOTS).solid);
        assert!((plate(&s, &geo(), &Ask { skin: Skin::Smoke, ..ASK }, &DOTS).veil.a - 0.74).abs() < 1e-6);
        let p = plate(&s, &geo(), &Ask { frosted: true, dark: false, ..ASK }, &DOTS);
        assert!(p.frosted && (p.veil.a - 0.55).abs() < 1e-6 && (p.veil.r * 255. - 200.).abs() < 0.01);
        assert!((plate(&s, &geo(), &Ask { frosted: true, amount: 1., ..ASK }, &DOTS).veil.a - 0.74).abs() < 1e-6, "more, where the slider wants more");
        assert!(plate(&s, &geo(), &Ask { amount: 0., ..ASK }, &DOTS[..0]).veil.a < plate(&s, &geo(), &ASK, &[]).veil.a);
    }
    #[test]
    fn the_strip_lies_behind_the_dock() {
        // Red above, blue below: the dock stands on the blue.
        let mut px = vec![];
        for y in 0..100 { for _ in 0..160 { px.extend_from_slice(if y < 90 { &[255, 0, 0, 255] } else { &[0, 0, 255, 255] }); } }
        let s = Strip::of(&Image::from_rgba(160, 100, &px), &geo(), (1707., 1067.));
        assert_eq!((s.low.len(), s.low[0], s.middle[0]), (214, [0., 0., 255.], [0., 0., 255.]));
        assert!(!arrow_other(&s, &plate(&s, &geo(), &ASK, &DOTS), 900.));
        assert!(Strip::behind(&[], 5.).is_none());
    }
}
