//! The numbers of the row: ui/dock.js, "layout" and "the loop". All in css px of the room of the dock (760 high, as wide as the screen).
use crate::mouse::CssRect;

/// Magnification: 1.6 times under the pointer, gone three icons further.
pub const GROW: f64 = 0.6;
pub const REACH: f64 = 3.;
/// The size of the Dock is that of the whole picture of an icon. At 54: tile 43.5, from one to the next 58, plate 74, under the tiles 15.2
/// of it, at the ends of the row 15.5, at the divider 26.3 more. All but the last number (under the plate) are parts of that size.
const SEEN: f64 = 103. / 128.;
const PITCH: f64 = 58. / 54.;
const HIGH: f64 = 74. / 54.;
const LOW: f64 = 15.2 / 54.;
const PAD: f64 = 15.5 / 54.;
const CUT: f64 = 26.3 / 54.;
const EDGE: f64 = 5.;
/// A finished icon is a tile of 103 in a picture of 128.
pub const AIR: f64 = 128. / 103.;
/// So far below its height it goes: `#shelf.away` in dock.css.
pub const SINKS: f64 = 48.;
/// How high a name is, and how much more its shadow needs.
pub const TIP: f64 = 24.;

/// s: a tile, pad: at the ends of the row inside the plate, low and over: under and above the tiles, tile: the size as chosen, tl and tr: the ends of
/// the plate at rest, first: the first pinned app, zone: an app dragged left of it gets pinned. All of them are whole pixels of the screen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Geo {
    pub w: f64, pub h: f64, pub k: f64, pub tile: f64, pub s: f64, pub big: f64, pub pitch: f64, pub pad: f64, pub low: f64, pub over: f64, pub edge: f64,
    pub top: f64, pub tl: f64, pub tr: f64, pub plate: f64, pub round: f64, pub cap: f64, pub first: f64, pub zone: f64, pub cut: Option<f64>,
}
/// How many icons stand in each group: Finder, Apps and date; pinned; running; folders and bin.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Count { pub own: usize, pub pinned: usize, pub running: usize, pub right: usize }

/// Math.round; a half that was lost in reckoning is still a half.
pub fn round(v: f64) -> f64 { (v + 0.500001).floor() }
impl Geo {
    pub fn snap(&self, v: f64) -> f64 { round(v * self.k) / self.k }
    /// Rest places only. Gives the middle of every icon from left to right. `want`: icon_size, `grows`: they are magnified.
    pub fn lay(&mut self, n: Count, want: f64, grows: bool) -> Vec<f64> {
        let all = (n.own + n.pinned + n.running + n.right) as f64;
        let split = n.right > 0;
        let mut want = want.clamp(36., 72.);
        let (mut s, mut pitch, mut cut, mut pad, mut wide);
        loop { // smaller until everything fits, the wave too, but never under 32 px
            s = self.snap(want * SEEN); pitch = self.snap(want * PITCH); cut = if split { self.snap(want * CUT) } else { 0. }; pad = self.snap(want * PAD);
            wide = all * pitch - (pitch - s) + cut + 2. * pad;
            let most = self.w - 2. * EDGE - if grows { GROW * REACH * pitch } else { 0. };
            if wide <= most { break; }
            if want <= 32. { // then they move closer
                pitch = ((most - cut - 2. * pad - s) / (all - 1.).max(1.) * self.k).floor() / self.k;
                wide = all * pitch - (pitch - s) + cut + 2. * pad;
                break;
            }
            want -= 1.;
        }
        self.s = s; self.tile = want; self.pad = pad; self.big = self.snap(s * (1. + GROW)); self.plate = self.snap(want * HIGH); self.low = self.snap(want * LOW);
        self.over = self.plate - s - self.low; self.edge = self.snap(EDGE); self.round = round(want * 0.42); self.cap = ((self.round + 26.) / 4.).ceil() * 4.;
        self.pitch = pitch; self.top = self.snap(self.h - self.edge - self.low - s);
        let mut x = self.snap((self.w - wide) / 2.);
        self.tl = x; x += pad;
        let mut out = Vec::with_capacity(all as usize);
        let mut place = |n: usize, x: &mut f64| for _ in 0..n { out.push(*x + s / 2.); *x += pitch; };
        place(n.own, &mut x); self.first = x + s / 2.;
        place(n.pinned, &mut x); self.zone = x;
        place(n.running, &mut x);
        self.cut = split.then(|| x + (cut - (pitch - s) - 1.) / 2.);
        x += cut;
        place(n.right, &mut x);
        self.tr = x - (pitch - s) + pad;
        out
    }
    pub fn plate_top(&self) -> f64 { self.snap(self.h - self.edge - self.plate) }
    /// The plate at rest: a window behind it is looked for there.
    pub fn plate_rect(&self) -> CssRect { CssRect { x: self.tl, y: self.plate_top(), w: self.tr - self.tl, h: self.plate } }
    /// From the edge of the screen up to a sheet that belongs to the icons: clear of grown ones.
    pub fn above(&self, grows: bool) -> f64 { self.edge + self.low + if grows { (self.s + self.over).max(self.big) } else { self.s + self.over } + 10. }
    /// The same for menus and folders.
    pub fn near(&self) -> f64 { self.edge + self.plate + 8. }
    /// How high the window is while nothing is dragged: grown icons with a name above them, or one that hops.
    pub fn high(&self) -> f64 { (self.edge + self.low + self.big.max(self.s + self.over) + 8. + TIP + 14.).ceil() }
    /// Where the window takes the mouse: the dock with its grown icons, 10 px on top, 6 at the sides and down to the edge of the screen.
    pub fn hot(&self, l: f64, r: f64, tall: f64) -> CssRect {
        let top = (self.h - self.edge - self.low - (self.s + self.over).max(self.s * tall) - 10.).floor();
        let x = (l.floor() - 6.).max(0.);
        CssRect { x, y: top, w: (r.ceil() + 6.).min(self.w) - x, h: self.h - top }
    }
}

/// How strong the magnification is (0 to 1), and where the pointer is.
#[derive(Clone, Copy, Debug, Default)]
pub struct Wave { pub k: f64, pub p: f64 }
impl Wave {
    pub fn scale(&self, g: &Geo, x: f64) -> f64 {
        let (r, d) = (REACH * g.pitch, x - self.p);
        1. + self.k * GROW * if d.abs() >= r { 0. } else { (1. + (std::f64::consts::PI * d / r).cos()) / 2. }
    }
    /// How far a point moves aside: the integral of the growth between it and the pointer, so the point under the pointer stays put.
    pub fn shift(&self, g: &Geo, x: f64) -> f64 {
        let r = REACH * g.pitch;
        if r <= 0. { return x; }
        let d = (x - self.p).clamp(-r, r);
        x + self.k * GROW / 2. * (d + r / std::f64::consts::PI * (std::f64::consts::PI * d / r).sin())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geo(w: f64, k: f64) -> Geo { Geo { w, h: 760., k, ..Geo::default() } }
    const SAMPLE: Count = Count { own: 3, pinned: 4, running: 1, right: 2 };

    /// The left edge of every tile as the page had it (getBoundingClientRect at 1.5), window 2561 x 1140 px, the sample data of ui/bridge.js.
    #[test]
    fn the_places_of_the_page() {
        // icon_size; tile, large tile, plate, room under the tiles; radius, end of the rim; upper edge of the tiles; plate from, how long; divider
        type Page = (f64, [f64; 4], [f64; 2], f64, [f64; 2], f64, [f64; 10]);
        let page: [Page; 4] = [
            (36., [28.667, 46., 49.333, 10.], [15., 44.], 716., [646., 415.333], 969.333, [656.667, 695.333, 734., 772.667, 811.333, 850., 888.667, 927.333, 983.333, 1022.]),
            (43., [34.667, 55.333, 58.667, 12.], [18., 44.], 708., [606.667, 494.667], 991.333, [619.333, 665.333, 711.333, 757.333, 803.333, 849.333, 895.333, 941.333, 1008., 1054.]),
            (54., [43.333, 69.333, 74., 15.333], [23., 52.], 696., [542.667, 622.], 1027.333, [558., 616., 674., 732., 790., 848., 906., 964., 1048., 1106.]),
            (72., [58., 92.667, 98.667, 20.], [30., 56.], 676.667, [438.667, 830.667], 1085.333, [459.333, 536.667, 614., 691.333, 768.667, 846., 923.333, 1000.667, 1113.333, 1190.667]),
        ];
        for (want, sizes, round, top, plate, cut, places) in page {
            let mut g = geo(2561. / 1.5, 1.5);
            let ours: Vec<f64> = g.lay(SAMPLE, want, true).iter().map(|x| x - g.s / 2.).collect();
            println!("icon size {want}\n  page {places:?}\n  ours {:?}", ours.iter().map(|x| (x * 1000.).round() / 1000.).collect::<Vec<_>>());
            let near = |a: &[f64], b: &[f64], most: f64| assert!(a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < most), "{want}: {a:?} {b:?}");
            near(&ours, &places, 0.01);
            near(&[g.s, g.big, g.plate, g.low, g.round, g.cap, g.top], &[sizes[0], sizes[1], sizes[2], sizes[3], round[0], round[1], top], 0.01);
            near(&[g.tl, g.tr - g.tl, g.snap(g.cut.unwrap())], &[plate[0], plate[1], cut], 0.01);
        }
    }

    #[test]
    fn many_icons_make_it_smaller_and_then_closer() {
        let mut g = geo(1280., 1.5);
        let few = g.lay(SAMPLE, 54., true);
        assert_eq!(g.tile, 54.);
        assert!(few.windows(2).all(|w| w[1] > w[0]));
        for n in [20, 30, 40, 60] {
            let all = g.lay(Count { pinned: n, ..SAMPLE }, 54., true);
            assert!(g.tile < 54. && g.tile >= 32. && g.tl >= 0. && g.tr <= 1280., "{n}: {g:?}");
            // With the wave too it stays on the screen.
            let most = GROW * REACH * g.pitch;
            assert!(g.tr - g.tl + most <= 1280. - 2. * EDGE + 1., "{n}: {} {most}", g.tr - g.tl);
            assert!(all.windows(2).all(|w| w[1] > w[0]));
        }
        assert_eq!(g.tile, 32.);
        assert!(g.pitch < g.snap(32. * PITCH), "they stand closer");
    }

    #[test]
    fn the_point_under_the_pointer_stays_and_nothing_overlaps() {
        let mut g = geo(1707., 1.5);
        let all = g.lay(Count { pinned: 14, ..SAMPLE }, 54., true);
        for p in [all[0], all[5] + 9., all[12] - 20., g.tr] {
            let w = Wave { k: 1., p };
            assert_eq!(w.shift(&g, p), p);
            let seen: Vec<(f64, f64)> = all.iter().map(|x| (w.shift(&g, *x), w.scale(&g, *x) * g.s / 2.)).collect();
            assert!(seen.windows(2).all(|a| a[1].0 - a[1].1 > a[0].0 + a[0].1), "{p}: {seen:?}");
        }
        assert!((Wave { k: 1., p: all[3] }.scale(&g, all[3]) - 1.6).abs() < 1e-9 && Wave { k: 1., p: all[3] }.scale(&g, all[6]) == 1.);
        assert_eq!(Wave { k: 0., p: 100. }.shift(&g, 500.), 500.);
    }

    #[test]
    fn without_folders_and_bin_there_is_no_divider() {
        let mut g = geo(1707., 1.);
        g.lay(Count { right: 0, ..SAMPLE }, 54., false);
        assert!(g.cut.is_none() && g.s == 43. && g.low + g.s + g.over == g.plate);
        assert_eq!(g.hot(600., 1000., 1.), CssRect { x: 594., y: (760. - 5. - g.plate - 10.).floor(), w: 412., h: 760. - (760. - 5. - g.plate - 10.).floor() });
    }
}
