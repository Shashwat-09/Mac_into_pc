//! What lies under the names: how bright the wallpaper is there (ui/desktop/shade.js), and where the widgets stand (ui/desktop/board.js).
use super::places::{Area, Screen};
use vt_draw::Image;

const W: usize = 96;
const H: usize = 60;
fn lin(v: f32) -> f32 { if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } }
/// The light of a small copy of the wallpaper, which covers the screen of w x h css px.
pub struct Light { all: Vec<f32>, w: f64, h: f64 }
impl Light {
    pub fn new(i: &Image, w: f64, h: f64) -> Option<Light> {
        if i.w() == 0 || i.h() == 0 || w <= 0. || h <= 0. { return None; }
        let (iw, ih) = (f64::from(i.w()), f64::from(i.h()));
        let k = (w / iw).max(h / ih);
        let (cw, ch) = ((w / k).round().clamp(1., iw) as u32, (h / k).round().clamp(1., ih) as u32);
        let small = i.cut((i.w() - cw) / 2, (i.h() - ch) / 2, cw, ch).scaled(W as u32, H as u32);
        let t: [f32; 256] = std::array::from_fn(|v| lin(v as f32 / 255.));
        Some(Light { all: small.bits().as_chunks::<4>().0.iter().map(|p| 0.2126 * t[p[2] as usize] + 0.7152 * t[p[1] as usize] + 0.0722 * t[p[0] as usize]).collect(), w, h })
    }
    fn most(&self, r: Area) -> f32 {
        let cut = |v: f64, n: usize| ((v * n as f64).floor().max(0.) as usize).min(n - 1);
        let mut most = 0f32;
        for j in cut(r.y / self.h, H)..=cut((r.y + r.h) / self.h, H) { for i in cut(r.x / self.w, W)..=cut((r.x + r.w) / self.w, W) { most = most.max(self.all[j * W + i]); } }
        most
    }
}
/// How much shadow brings white words to 4.5:1 there, 0 to 1. Without a picture: all of it.
pub fn halo(l: Option<&Light>, words: Area) -> f32 {
    let Some(l) = l else { return 1. };
    let v = (l.most(words).powf(1. / 2.2) - 0.49) / 0.51;
    (v.clamp(0., 1.) * 40.).ceil() / 40.
}
/// The words of an icon in its place.
pub fn words(place: Area, icon: i32, lines: i32) -> Area { Area { x: place.x + 5., y: place.y + f64::from(icon) + 10., w: place.w - 10., h: if lines > 1 { 32. } else { 16. } } }

// ---------- the widgets ----------
const UNIT: f64 = 90.;
const GAP: f64 = 16.;
const EDGE: f64 = 16.;
const HEAD: f64 = 14.;
fn units(size: &str) -> (i32, i32) { match size { "m" => (4, 2), "l" => (4, 4), _ => (2, 2) } }
fn over(a: &Area, b: &Area) -> bool { a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h }
/// The cards that show, in css px: size, x and y of each as saved, and the gadgets of other programs. Whoever can stand where it was saved does; the others
/// come to the nearest free place, the large ones first; what finds none does not show.
pub fn covers(items: &[(&str, i32, i32)], s: Screen, others: &[Area]) -> Vec<Area> {
    let (cols, rows) = (((s.w - EDGE) / UNIT).floor() as i32, ((s.h - s.bottom - s.top - HEAD + GAP) / UNIT).floor() as i32);
    let rect = |size: &str, x: i32, y: i32| { let (c, r) = units(size); Area { x: EDGE + f64::from(x) * UNIT, y: s.top + HEAD + f64::from(y) * UNIT, w: f64::from(c) * UNIT - GAP, h: f64::from(r) * UNIT - GAP } };
    let open = |size: &str, x: i32, y: i32, taken: &[Area]| { let (c, r) = units(size); x >= 0 && y >= 0 && x + c <= cols && y + r <= rows && { let a = rect(size, x, y); !taken.iter().any(|t| over(&a, t)) } };
    let (mut taken, mut out, mut later) = (others.to_vec(), vec![], vec![]);
    for i in items { if open(i.0, i.1, i.2, &taken) { let r = rect(i.0, i.1, i.2); taken.push(r); out.push(r); } else { later.push(i); } }
    later.sort_by_key(|i| { let (c, r) = units(i.0); -(c * r) });
    for i in later {
        let from = rect(i.0, i.1, i.2);
        let mut best: Option<(f64, Area)> = None;
        for x in 0..cols { for y in 0..rows {
            let a = rect(i.0, x, y);
            let d = (a.x - from.x).powi(2) + (a.y - from.y).powi(2);
            if best.is_none_or(|b| d < b.0) && open(i.0, x, y, &taken) { best = Some((d, a)); }
        } }
        if let Some((_, r)) = best { taken.push(r); out.push(r); }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_shadow_is_as_dense_as_the_ground_needs_it() {
        let two: Vec<u8> = (0..200 * 100).flat_map(|i| { let v = match i % 200 { 0..=79 => 20, 80..=119 => 125, _ => 255 }; [v, v, v, 255] }).collect();
        let l = Light::new(&Image::from_rgba(200, 100, &two), 1600., 800.).unwrap();
        let at = |x: f64| halo(Some(&l), Area { x, y: 300., w: 114., h: 32. });
        assert_eq!((at(100.), at(700.), at(1300.)), (0., 0., 1.), "none up to the grey 125, all of it on white");
        assert!((0.0..=1.).contains(&at(880.)) && halo(None, Area::default()) == 1.);
    }
    #[test]
    fn widgets_step_aside_as_on_the_page() {
        // The same as in cards/board.rs: 2560 x 1440 at 150 %.
        let all = [("s", 0, 6), ("s", 0, 8), ("m", 0, 0), ("m", 0, 2), ("s", 0, 4)];
        let r = covers(&all, Screen { w: 1706.67, h: 960., top: 34., bottom: 82. }, &[]);
        assert_eq!(r.len(), 5);
        assert_eq!((r[0], r[4]), (Area { x: 16., y: 588., w: 164., h: 164. }, Area { x: 16. + 180., y: 48. + 630., w: 164., h: 164. }), "the last one comes to 2, 7");
        assert!(covers(&all, Screen { w: 1706.67, h: 960., top: 34., bottom: 82. }, &[Area { x: 0., y: 0., w: 1700., h: 960. }]).is_empty());
    }
}
