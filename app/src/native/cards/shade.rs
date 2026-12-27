//! How bright the wallpaper is under a card, as in ui/desktop/shade.js: how much shade white words need on clear glass over it.
use vt_draw::{Image, R};

const W: usize = 96;
const H: usize = 60;
fn lin(v: f32) -> f32 { if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } }

/// The light of a small copy of the wallpaper, which covers a screen of w x h css px.
#[derive(Clone)]
pub struct Shade { light: Vec<f32>, w: f32, h: f32 }
impl Shade {
    pub fn new(i: &Image, w: f32, h: f32) -> Option<Shade> {
        if i.w() == 0 || i.h() == 0 || w <= 0. || h <= 0. { return None; }
        // As a wallpaper covers the screen: what sticks out at two sides is cut off. The picture is soft: how it is made smaller does not matter.
        let (iw, ih) = (i.w() as f32, i.h() as f32);
        let k = (w / iw).max(h / ih);
        let (cw, ch) = ((w / k).round().clamp(1., iw) as u32, (h / k).round().clamp(1., ih) as u32);
        let small = i.cut((i.w() - cw) / 2, (i.h() - ch) / 2, cw, ch).scaled(W as u32, H as u32);
        let t: [f32; 256] = std::array::from_fn(|v| lin(v as f32 / 255.));
        let light = small.bits().as_chunks::<4>().0.iter().map(|p| 0.2126 * t[p[2] as usize] + 0.7152 * t[p[1] as usize] + 0.0722 * t[p[0] as usize]).collect();
        Some(Shade { light, w, h })
    }
    /// The brightest spot under a rectangle.
    fn most(&self, r: R) -> f32 {
        let cut = |v: f32, n: usize| ((v * n as f32).floor().max(0.) as usize).min(n - 1);
        let mut most = 0f32;
        for j in cut(r.y / self.h, H)..=cut(r.bottom() / self.h, H) { for i in cut(r.x / self.w, W)..=cut(r.right() / self.w, W) { most = most.max(self.light[j * W + i]); } }
        most
    }
}
/// How dense the dark tint of the glass has to be, 0 to 1: as clear as the words allow. Without a picture: for a white one.
pub fn veil(shade: Option<&Shade>, r: R) -> f32 {
    const TINT: f32 = 0.022;
    const GOAL: f32 = 4.6;
    let most = shade.map_or(1., |s| s.most(r));
    let (under, s) = (1.05 / GOAL - 0.05, |v: f32| v.powf(1. / 2.2));
    if most <= under { 0. } else { (s(most) - s(under)) / (s(most) - s(TINT)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dark_ground_needs_no_shade_and_white_most() {
        let two: Vec<u8> = (0..200 * 100).flat_map(|i| { let v = if i % 200 < 100 { 20 } else { 255 }; [v, v, v, 255] }).collect();
        let s = Shade::new(&Image::from_rgba(200, 100, &two), 1600., 800.).unwrap();
        assert_eq!(veil(Some(&s), R::new(16., 48., 164., 164.)), 0.);
        let white = veil(Some(&s), R::new(1000., 48., 164., 164.));
        assert!((white - veil(None, R::default())).abs() < 1e-4 && (0.5..0.8).contains(&white), "{white}");
        assert_eq!(veil(Some(&s), R::new(700., 48., 344., 164.)), white, "the brightest spot counts");
    }
}
