//! A folder of the dock as a fan: ui/dock/fan.js. The files stand above their icon in a gentle bend, each leans a little more than the one below it.
use crate::mouse::CssRect;
use super::geo::round;

/// How far the row leans aside, in steps, times the square of the place; degrees more with every place.
const BEND: f64 = 0.0115;
const LEAN: f64 = 1.3;
/// The widest name capsule, between it and the picture, and the capsule of the last place.
pub const NAME: f64 = 268.;
pub const GAP: f64 = 10.;
const WORDS: f64 = 140.;
/// The first place stands this much lower than a step.
const FOOT: f64 = 0.36;
const MOST: usize = 9;
fn sin(deg: f64) -> f64 { deg.to_radians().sin() }

/// The middle of a picture, from the middle of the icon and the upper edge of the plate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot { pub x: f64, pub y: f64, pub lean: f64 }
#[derive(Clone, Debug, PartialEq)]
pub struct Plan { pub size: f64, pub shown: usize, pub turned: bool, pub places: Vec<Spot> }
/// Around everything: the sheet, and where the middle of the icon is in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Around { pub w: f64, pub h: f64, pub x: f64 }

/// tile: size of the dock, room: height above the plate, x: middle of the icon, wide: width of the window, files: how many there are. One place is
/// always "More in Finder".
pub fn plan(tile: f64, room: f64, x: f64, wide: f64, files: usize) -> Plan {
    let size = round(tile * 1.04);
    // The last capsule leans up: its far end reaches higher than the picture beside it.
    let reach = |n: usize| (room - (size / 2.).max(sin(LEAN * n as f64) * (size / 2. + GAP + WORDS) + 13.)) / (n as f64 - FOOT);
    let mut shown = files.min(MOST);
    while shown > 1 && reach(shown + 1) < size * 0.92 { shown -= 1; }
    let n = shown + 1;
    let step = (tile * 1.185).min(reach(n));
    let turned = x < NAME + size && x < wide / 2.; // no room for names at the left: the whole fan is mirrored
    let (free, last) = ((if turned { x } else { wide - x }) - size / 2. - 10., BEND * step * (n * n) as f64);
    let bend = if last > free { (free / last).max(0.) } else { 1. } * if turned { -1. } else { 1. };
    let places = (1..=n).map(|n| n as f64).map(|n| Spot { x: bend * BEND * step * n * n, y: -(step * (n - FOOT)), lean: bend * LEAN * n }).collect();
    Plan { size, shown, turned, places }
}

impl Plan {
    pub fn around(&self) -> Around {
        let last = self.places.last().copied().unwrap_or(Spot { x: 0., y: 0., lean: 0. });
        let (names, far) = (NAME + GAP + self.size / 2., last.x.abs() + self.size / 2. + 6.);
        let drop = sin(last.lean.abs()) * names;
        Around { w: (names + far).ceil(), h: (-last.y + self.size / 2. + (drop - self.size / 2. + 14.).max(4.)).ceil(), x: (if self.turned { far } else { names }).ceil() }
    }
    /// Where the mouse finds something. For each place its picture (with the button at the corner, and so far that it meets the next one) and its name. A
    /// name leans and a rect does not, so it is cut into pieces that rise 12 px at the most. names: the widths of the capsules, left and top: of the sheet.
    pub fn spots(&self, b: &Around, names: &[f64], left: f64, top: f64) -> Vec<CssRect> {
        let mut out = vec![];
        for (at, name) in self.places.iter().zip(names) {
            let (s, c) = at.lean.to_radians().sin_cos();
            let (up, long) = (s.abs(), GAP + name);
            let n = (long * up / 12.).ceil().max(1.);
            // d: from the middle of the picture, around which the place is turned
            let mut piece = |d: f64, w: f64, h: f64| {
                let (x, y) = (left + b.x + at.x + d * c, top + b.h + at.y + d * s);
                let (hw, hh) = ((w * c + h * up) / 2., (w * up + h * c) / 2.);
                let (l, t) = ((x - hw).floor(), (y - hh).floor());
                out.push(CssRect { x: l, y: t, w: (x + hw).ceil() - l, h: (y + hh).ceil() - t });
            };
            piece(0., self.size + 14., self.size + 14.);
            for k in 0..n as usize { piece((if self.turned { 1. } else { -1. }) * (self.size / 2. + long * (k as f64 + 0.5) / n), long / n, 24.); }
        }
        out
    }
    /// Which place lies under a point (from the corner of the sheet), and where in it, turned back: from the middle of its picture.
    pub fn under(&self, b: &Around, names: &[f64], x: f64, y: f64) -> Option<(usize, f64, f64)> {
        let side = if self.turned { 1. } else { -1. };
        self.places.iter().zip(names).enumerate().rev().find_map(|(i, (at, name))| {
            let (s, c) = at.lean.to_radians().sin_cos();
            let (dx, dy) = (x - b.x - at.x, y - b.h - at.y);
            let (px, py) = (dx * c + dy * s, dy * c - dx * s);
            let half = self.size / 2.;
            let picture = px.abs() <= half && py.abs() <= half;
            let button = i < self.shown && (px + half + 4. - 11.).powi(2) + (py + half + 4. - 11.).powi(2) <= 14. * 14.;
            let beside = px * side - half;
            (picture || button || ((0. ..=GAP + name).contains(&beside) && py.abs() <= 12.)).then_some((i, px, py))
        })
    }
    /// They come out of the icon one after the other; the last one stands after 240 ms. For one place at `ms`: how far it still is from its own place
    /// (1: in the icon), how large and how dense it is.
    pub fn rise(&self, i: usize, ms: f64) -> (f64, f64, f64) {
        let each = 9f64.min(72. / (self.places.len() as f64 - 1.).max(1.));
        let t = crate::native::hud::moves::curve([0.2, 0.8, 0.3, 1.], ((ms - i as f64 * each) / 168.) as f32) as f64;
        (1. - t, 0.35 + 0.65 * t, (t / 0.55).min(1.))
    }
    pub fn risen(&self, ms: f64) -> bool { ms >= 168. + 72. }
}

/// Names too long for their capsule lose their middle: the ending tells what it is. `wide`: how wide a text is.
pub fn shorten(name: &str, wide: impl Fn(&str) -> f64) -> String {
    let fits = |s: &str| wide(s) <= NAME - 26.;
    if fits(name) { return name.into(); }
    let all: Vec<char> = name.chars().collect();
    let cut = |n: usize| {
        let end = 12.min(n / 2);
        let (a, b): (String, String) = (all[..n - end].iter().collect(), all[all.len() - end..].iter().collect());
        format!("{}\u{2026}{}", a.trim_end(), b.trim_start())
    };
    let mut n = (all.len() - 1).min(80);
    while n > 4 && !fits(&cut(n)) { n -= 1; }
    cut(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nine_files_and_the_way_to_the_rest() {
        let p = plan(54., 677., 1000., 1707., 43);
        assert_eq!((p.shown, p.places.len(), p.turned, p.size), (9, 10, false, 56.));
        assert!(p.places.windows(2).all(|w| w[1].y < w[0].y && w[1].x > w[0].x && w[1].lean > w[0].lean));
        assert!((p.places[9].lean - 13.).abs() < 1e-9);
        assert!(28. - p.places[9].y <= 677., "it stays in the room");
        assert_eq!(plan(54., 677., 1000., 1707., 2).places.len(), 3);
        assert_eq!(plan(54., 677., 1000., 1707., 0).places.len(), 1, "an empty folder opens in the Finder");
        assert!(plan(72., 420., 1000., 1707., 43).shown < 9, "a low screen");
    }

    #[test]
    fn at_the_left_edge_it_is_mirrored() {
        let p = plan(54., 677., 120., 1707., 9);
        assert!(p.turned && p.places.iter().all(|s| s.x <= 0. && s.lean <= 0.));
        assert!(p.places.last().unwrap().x > -120., "it stays on the screen");
        assert!((p.around().x - (p.places.last().unwrap().x.abs() + 28. + 6.).ceil()).abs() < 1e-9);
    }

    /// What the page sent to the mouse thread for its eight sample files, icon at 1069.67, window 1707.33 x 760: pictures and names from below.
    const PAGE: [[i32; 4]; 23] = [
        [1034, 603, 73, 73], [894, 623, 150, 29], [1036, 539, 74, 74], [926, 557, 120, 30], [1039, 474, 75, 76], [955, 491, 95, 31], [1043, 409, 77, 77], [981, 426, 74, 32], [910, 420, 74, 31],
        [1049, 345, 79, 78], [960, 357, 102, 36], [1057, 280, 79, 80], [985, 292, 86, 36], [904, 281, 86, 36], [1065, 215, 82, 81], [1011, 229, 70, 35], [947, 218, 69, 35], [1076, 151, 82, 82],
        [1022, 163, 70, 36], [957, 151, 70, 36], [1088, 86, 83, 84], [1058, 101, 47, 33], [1018, 93, 46, 33],
    ];
    #[test]
    fn the_mouse_finds_the_pictures_and_the_names() {
        let p = plan(54., 676.667, 1069.667, 1707.333, 8);
        let b = p.around();
        let names = [138., 108., 83., 133., 89., 154., 121., 122., 115.];
        let (left, top) = (round(1069.667 - b.x), 680.667 - b.h);
        let spots = p.spots(&b, &names, left, top);
        assert_eq!((left, spots.len()), (764., 24));
        for (r, page) in spots.iter().zip(PAGE) { assert!([r.x, r.y, r.w, r.h].iter().zip(page).all(|(a, b)| (a - b as f64).abs() <= 1.), "{r:?} {page:?}"); }
        for i in [0, 4, 8] {
            let at = p.places[i];
            assert_eq!(p.under(&b, &names, b.x + at.x, b.h + at.y).map(|u| u.0), Some(i));
            // In the middle of its name.
            let (s, c) = at.lean.to_radians().sin_cos();
            let (x, y) = (b.x + at.x - 80. * c, b.h + at.y - 80. * s);
            assert_eq!(p.under(&b, &names, x, y).map(|u| u.0), Some(i));
            assert!(spots.iter().any(|r| { let (x, y) = (x + left, y + top); x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h }), "{i}");
        }
        assert!(p.under(&b, &names, 5., 5.).is_none() && p.under(&b, &names, b.x + 60., b.h - 20.).is_none());
    }

    #[test]
    fn a_long_name_loses_its_middle() {
        let wide = |s: &str| s.chars().count() as f64 * 7.;
        assert_eq!(shorten("short.pdf", wide), "short.pdf");
        let long = shorten("A very long name of a file that nobody can read at once, version 12.docx", wide);
        assert!(long.contains('\u{2026}') && long.ends_with("n 12.docx") && wide(&long) <= NAME - 26., "{long}");
    }

    #[test]
    fn they_rise_one_after_the_other() {
        let p = plan(54., 677., 1000., 1707., 43);
        assert_eq!((p.rise(0, 0.), p.rise(9, 60.)), ((1., 0.35, 0.), (1., 0.35, 0.)));
        assert_eq!((p.rise(9, 240.), p.risen(240.)), ((0., 1., 1.), true));
        assert!(p.rise(0, 80.).0 < p.rise(5, 80.).0);
    }
}
