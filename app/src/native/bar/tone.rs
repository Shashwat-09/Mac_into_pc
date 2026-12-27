//! White or black ink, whichever can be read on more of what lies behind the bar, and what helps to read it: `tint` and its helpers in
//! ui/menubar.js. Each side has its own ink, since a wallpaper is often dark at one end and light at the other; and so may some of its items.
use crate::native::hud::glass::contrast;
use vt_draw::{Colour, Image};

pub type Rgb = [f64; 3];
pub const WHITE: Rgb = [255.; 3];
pub const INK: Rgb = [21., 20., 26.];
const BLACK: Rgb = [0.; 3];
/// Columns and rows of the small picture of what lies under the bar.
const WIDE: usize = 160;
const ROWS: usize = 4;

fn mix(a: Rgb, b: Rgb, k: f64) -> Rgb { [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k) }
pub fn colour(c: Rgb) -> Colour { let [r, g, b] = c.map(|v| (v.round() / 255.) as f32); Colour { r, g, b, a: 1. } }

/// The strip of blurred wallpaper under the bar as a few hundred colours.
pub struct Strip(Vec<Rgb>);
impl Strip {
    /// Windows lays a picture down so that it fills the screen. `whole`, `high`: the screen in css px, `bar`: how high the bar is.
    pub fn of(i: &Image, whole: f64, high: f64, bar: f64) -> Option<Strip> {
        let (iw, ih) = (i.w() as f64, i.h() as f64);
        if iw < 1. || ih < 1. || whole <= 0. || high <= 0. { return None; }
        let k = (whole / iw).max(high / ih);
        let (left, top) = ((iw - whole / k) / 2., (ih - high / k) / 2.);
        let (sx, sy) = (whole / k / WIDE as f64, bar / k / ROWS as f64);
        let mut out = Vec::with_capacity(WIDE * ROWS);
        for y in 0..ROWS { for x in 0..WIDE { out.push(mean(i, left + x as f64 * sx, top + y as f64 * sy, sx, sy)); } }
        Some(Strip(out))
    }
    /// What lies behind a place; `rim`: so much at both ends of it is empty.
    fn behind(&self, x: f64, w: f64, rim: f64, whole: f64) -> Vec<Rgb> {
        let (from, to) = (((x + rim) / whole * WIDE as f64).floor(), ((x + w - rim) / whole * WIDE as f64).ceil());
        self.0.iter().enumerate().filter(|(i, _)| { let c = (i % WIDE) as f64; c >= from && c < to }).map(|(_, c)| *c).collect()
    }
}
/// The mean of a piece of a picture, with the parts of pixels at its edges.
fn mean(i: &Image, x: f64, y: f64, w: f64, h: f64) -> Rgb {
    let (iw, ih, bits) = (i.w() as usize, i.h() as usize, i.bits());
    let span = |from: f64, long: f64, most: usize| {
        let (a, b) = (from.clamp(0., most as f64), (from + long).clamp(0., most as f64));
        let first = (a.floor() as usize).min(most - 1);
        (first..(b.ceil() as usize).clamp(first + 1, most)).map(move |p| (p, ((p + 1) as f64).min(b) - (p as f64).max(a))).map(|(p, k)| (p, k.max(1e-6))).collect::<Vec<_>>()
    };
    let (across, down) = (span(x, w, iw), span(y, h, ih));
    let (mut sum, mut all) = ([0.; 3], 0.);
    for (py, ky) in &down { for (px, kx) in &across {
        let (p, k) = (&bits[(py * iw + px) * 4..][..3], kx * ky);
        for c in 0..3 { sum[c] += p[2 - c] as f64 * k; }
        all += k;
    } }
    sum.map(|v| (v / all).round())
}

fn share(ink: Rgb, on: &[Rgb]) -> f64 { on.iter().filter(|g| contrast(ink, **g) < 4.5).count() as f64 / on.len() as f64 }
/// How badly it reads: 0 where all is well. White on white is worse than black on blue, which a glow can still help.
fn pain(ink: Rgb, on: &[Rgb]) -> f64 { on.iter().map(|g| (4.5 / contrast(ink, *g) - 1.).max(0.)).sum::<f64>() / on.len() as f64 }
fn lost(ink: Rgb, on: &[Rgb]) -> bool { on.iter().filter(|g| contrast(ink, **g) < 3.).count() as f64 > on.len() as f64 * 0.1 }
fn on_colour(bg: Rgb) -> Rgb {
    let ink = if contrast(WHITE, bg) >= contrast(INK, bg) { WHITE } else { INK };
    // Mid tones: only the pure ones do.
    if contrast(ink, bg) >= 4.5 { ink } else if contrast(WHITE, bg) >= contrast(BLACK, bg) { WHITE } else { BLACK }
}

/// What stands around the letters. `Glow`: an item on the border of two colours, which no ink suits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shade { None, Soft, Strong, Light, Glow }
/// ink; bright: it is the white one; open: the capsule behind an open item.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wear { pub ink: Rgb, pub bright: bool, pub open: Colour, pub shade: Shade }

/// blind: nobody knows what is behind it.
fn wear(ink: Rgb, on: &[Rgb], bg: bool, blind: bool) -> Wear {
    let bright = ink == WHITE;
    // The capsule is a touch of the ink itself. Where that would cost the text its contrast, it goes the other way.
    let own = if bright { 0.22 } else { 0.12 };
    let most = on.iter().filter(|g| contrast(ink, mix(**g, ink, own)) < 3.).count() as f64 > on.len() as f64 / 5.;
    let open = if !most { colour(ink).a(own as f32) } else if bright { Colour::BLACK.a(0.24) } else { Colour::WHITE.a(0.4) };
    let hard = share(ink, on) > 0.02 || blind;
    let shade = match (bg, bright, hard) { (true, ..) | (_, false, false) => Shade::None, (_, true, true) => Shade::Strong, (_, true, false) => Shade::Soft, _ => Shade::Light };
    Wear { ink, bright, open, shade }
}

/// Where an item stands, css px. `rim`: so much at both ends of it is empty.
#[derive(Clone, Copy, Debug)]
pub struct Spot { pub x: f64, pub w: f64, pub rim: f64 }
pub struct Side { pub all: Wear, pub own: Vec<Option<Wear>> }

/// The ink of one side and of those of its items that take another one. `left`: it is the left side; `whole`: how wide the bar is.
pub fn side(left: bool, place: Spot, items: &[Spot], whole: f64, strip: Option<&Strip>, bg: Option<Rgb>) -> Side {
    let at = |s: &Spot| strip.map(|t| t.behind(s.x, s.w, s.rim, whole)).unwrap_or_default();
    let under = at(&place);
    let grounds = match bg { Some(c) => vec![c], None if !under.is_empty() => under.clone(), None => vec![[90.; 3]] };
    let mut ink = match bg { Some(c) => on_colour(c), None if share(WHITE, &grounds) <= share(INK, &grounds) + 0.1 => WHITE, None => INK };
    let mut turned = 0;
    let not = |c: Rgb| if c == WHITE { INK } else { WHITE };
    // From the middle of the bar outwards, as many items as gain by it take the other ink. One change at the most, so that a side stays calm.
    let mut row: Vec<(usize, Vec<Rgb>)> = if bg.is_some() || under.is_empty() { vec![] } else { items.iter().map(at).enumerate().filter(|(_, g)| !g.is_empty()).collect() };
    if left { row.reverse(); }
    let bad: Vec<[f64; 2]> = row.iter().map(|(_, g)| [pain(WHITE, g), pain(INK, g)]).collect();
    let cost = |outer: Rgb, n: usize| bad.iter().enumerate().map(|(i, b)| b[usize::from((if i < n { not(outer) } else { outer }) != WHITE)]).sum::<f64>();
    let mut least = cost(ink, 0);
    for outer in [WHITE, INK] { for n in 0..row.len() { let c = cost(outer, n); if c < least - 0.1 { (least, ink, turned) = (c, outer, n); } } }
    // An item right on the border of two colours cannot be right for both: it keeps the ink of its neighbours and gets more light (or shadow) behind it.
    let mut own = vec![None; items.len()];
    for (i, (n, g)) in row.iter().enumerate() {
        let c = if i < turned { not(ink) } else { ink };
        let edge = lost(c, g);
        if i < turned || edge { let w = wear(c, g, false, false); own[*n] = Some(if edge { Wear { shade: Shade::Glow, ..w } } else { w }); }
    }
    let rest: Vec<Rgb> = if turned > 0 { row[turned..].iter().flat_map(|(_, g)| g.iter().copied()).collect() } else { grounds };
    Side { all: wear(ink, &rest, bg.is_some(), under.is_empty()), own }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two colours side by side, the second from `at` (0 to 1) on.
    fn two(a: [u8; 3], b: [u8; 3], at: f64) -> Image {
        let rgba: Vec<u8> = (0..60).flat_map(|_| (0..160).flat_map(move |x| { let c = if (x as f64) < 160. * at { a } else { b }; [c[0], c[1], c[2], 255] })).collect();
        Image::from_rgba(160, 60, &rgba)
    }
    fn strip(a: [u8; 3], b: [u8; 3], at: f64) -> Strip { Strip::of(&two(a, b, at), 1600., 600., 34.).unwrap() }
    fn spots(n: usize) -> Vec<Spot> { (0..n).map(|i| Spot { x: 10. + 50. * i as f64, w: 50., rim: 6. }).collect() }

    #[test]
    fn the_strip_shows_what_windows_shows_under_the_bar() {
        // A wide picture on a square screen: only its middle half is seen.
        let s = Strip::of(&two([0; 3], [200; 3], 0.5), 600., 450., 34.).unwrap();
        assert_eq!((s.0.len(), s.0[0], s.0[79], s.0[80], s.0[639]), (640, [0.; 3], [0.; 3], [200.; 3], [200.; 3]));
        assert_eq!(s.behind(300., 300., 0., 600.), vec![[200.; 3]; 320]);
        assert!(s.behind(700., 10., 0., 600.).is_empty());
        assert!(Strip::of(&two([0; 3], [0; 3], 0.5), 0., 1., 34.).is_none());
    }

    #[test]
    fn a_side_has_the_ink_that_can_be_read() {
        let of = |s: &Strip| side(true, Spot { x: 9., w: 260., rim: 0. }, &spots(5), 1600., Some(s), None);
        let (dark, light) = (of(&strip([20; 3], [20; 3], 0.5)), of(&strip([240; 3], [240; 3], 0.5)));
        assert_eq!((dark.all.ink, dark.all.shade, light.all.ink, light.all.shade), (WHITE, Shade::Soft, INK, Shade::None));
        assert!(dark.own.iter().chain(&light.own).all(Option::is_none));
        // From 136 px on light: the two outer ones stay white, the others turn; the one on the border glows.
        let both = of(&strip([20; 3], [240; 3], 0.085));
        assert!(both.all.ink != both.own[4].unwrap().ink && both.own[4].unwrap().ink == INK && both.all.ink == WHITE);
        assert!(both.own.iter().flatten().any(|w| w.shade == Shade::Glow));
    }

    #[test]
    fn over_a_colour_of_its_own_there_is_no_shade_and_without_a_picture_a_strong_one() {
        let place = Spot { x: 0., w: 300., rim: 0. };
        for (bg, ink) in [([30.; 3], WHITE), ([245., 245., 247.], INK), ([122.; 3], BLACK), ([110.; 3], WHITE)] {
            let s = side(false, place, &spots(3), 1600., Some(&strip([255; 3], [0; 3], 0.5)), Some(bg));
            assert_eq!((s.all.ink, s.all.shade, s.own), (ink, Shade::None, vec![None; 3]), "{bg:?}");
        }
        let blind = side(false, place, &spots(3), 1600., None, None);
        assert_eq!((blind.all.ink, blind.all.shade), (WHITE, Shade::Strong));
    }
}
