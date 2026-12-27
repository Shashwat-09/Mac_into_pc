//! Our own drawings of the dock, in the shape and size of a tile: "own drawings" of ui/dock.js. 100 units are the side of a tile. Each is drawn once into a
//! picture and then used like the icon of an app. Not inside of `paint`: a picture cannot be begun while another one is drawn.
use std::fmt::Write;
use vt_draw::{render, Align, Canvas, Colour, Font, Image, R};

use crate::settings::IconStyle;

/// The outline of a tile, as app/src/icons.rs cuts the icons of apps: each corner is three curves, given as distances from the two edges.
const BENDS: [(f32, f32); 10] = [(1.5287, 0.), (1.0885, 0.), (0.8684, 0.), (0.6315, 0.0749), (0.3728, 0.1691), (0.1691, 0.3728), (0.0749, 0.6315), (0., 0.8684), (0., 1.0885), (0., 1.5287)];
fn corners() -> Vec<(f32, f32)> {
    let mut out = vec![];
    for i in 0..4 {
        for j in 0..10 {
            let (a, b) = BENDS[if i % 2 == 1 { 9 - j } else { j }];
            let (a, b) = (a * 25.5, b * 25.5);
            out.push(match i { 0 => (100. - a, b), 1 => (100. - a, 100. - b), 2 => (a, 100. - b), _ => (a, b) });
        }
    }
    out
}
fn path(all: &[(f32, f32)], out: &mut String) {
    for (i, c) in all.as_chunks::<10>().0.iter().enumerate() {
        let _ = write!(out, "{}{:.3} {:.3}", if i == 0 { 'M' } else { 'L' }, c[0].0, c[0].1);
        for p in c[1..].as_chunks::<3>().0 { let _ = write!(out, "C{:.3} {:.3} {:.3} {:.3} {:.3} {:.3}", p[0].0, p[0].1, p[1].0, p[1].1, p[2].0, p[2].1); }
    }
    out.push('Z');
}
fn tile() -> String { let mut s = String::new(); path(&corners(), &mut s); s }
/// The thin light at its edge: the tile without a smaller one, which runs the other way round.
fn rim(from: f32, wide: f32) -> String {
    let small = |d: f32| corners().into_iter().map(move |(x, y)| (50. + (x - 50.) * (1. - d / 50.), 50. + (y - 50.) * (1. - d / 50.)));
    let mut s = String::new();
    path(&small(from).collect::<Vec<_>>(), &mut s);
    let mut back: Vec<_> = small(from + wide).collect();
    back.reverse();
    path(&back, &mut s);
    s
}

const DYES: [u32; 9] = [0xff9230, 0x30c759, 0xff4245, 0x1a8dff, 0xffc800, 0xa550e8, 0x8e8e93, 0x19b9e6, 0xff3b6b];
const PAINTS: [(u32, u32); 5] = [(0x4aa8ff, 0x0a6fe0), (0x7d8696, 0x4b5262), (0xff9d57, 0xe8601c), (0x58cf7e, 0x1f9a4c), (0xb889f5, 0x7a45d1)];
/// Three sheets of paper, each with its upper and lower end.
const PAPERS: [(&str, f32, f32); 3] = [("M24 24 21 13 29 5 40 8 45 17 42 26Z", 5., 26.), ("M55 26 53 12 63 5 75 9 78 18 73 25Z", 5., 26.), ("M35 28 34 13 42 3 54 2 63 11 62 27Z", 2., 28.)];
const CREASES: &str = "M42 3 46 13 34 13M46 13 57 16 63 11M46 13 44 26M29 5 32 14 24 24M63 5 66 15 78 18";
const TUB: &str = "M5 12C5.5 19.5 14 20.5 22 20.5H78C86 20.5 94.5 19.5 95 12L84.5 91Q83.5 98.5 76 98.5H24Q16.5 98.5 15.5 91Z";
/// The rim of the bin: a flat ring around 50, 11.75.
const LIP: &str = "M19 3.5H81A15 8.25 0 0 1 81 20H19A15 8.25 0 0 1 19 3.5Z";
/// A bent arrow: the way to the rest of the files.
pub const MORE: &str = "M56 24 88 51 56 78V62C36 61 23 66 13 78 13 54 27 40 56 39Z";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look { pub style: IconStyle, pub accent: Colour }
#[derive(Clone, Debug, PartialEq)]
pub enum Face { Apps, Date { week: String, day: u32 }, Bin { full: bool }, Folder, Letter(String), /** the tile with an arrow of an open folder */ Shutter { ink: Colour, thin: bool } }

/// "Saturday, December 26", for a screen reader.
pub fn long_date() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let day = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"][t.wDayOfWeek as usize % 7];
    let month = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"][(t.wMonth.max(1) as usize - 1) % 12];
    format!("{day}, {month} {}", t.wDay)
}
/// Three weekday letters and the day.
pub fn today() -> Face {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    Face::Date { week: ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][t.wDayOfWeek as usize % 7].into(), day: t.wDay as u32 }
}

const DOWN: ((f32, f32), (f32, f32)) = ((0., 0.), (0., 100.));
struct Pen<'a> { c: &'a mut Canvas, r: R }
impl Pen<'_> {
    fn fill(&mut self, d: &str, from: (f32, f32), to: (f32, f32), stops: &[(f32, Colour)]) { self.c.svg_gradient(d, 100., 100., self.r, from, to, stops); }
    fn px(&self, v: f32) -> f32 { v * self.r.w / 100. }
    fn at(&self, x: f32, y: f32, w: f32, h: f32) -> R { R::new(self.r.x + self.px(x), self.r.y + self.px(y), self.px(w), self.px(h)) }
    fn ground(&mut self, top: Colour, low: Colour) { self.fill(&tile(), DOWN.0, DOWN.1, &[(0., top), (1., low)]); }
    fn light(&mut self) {
        let w = |a| Colour::WHITE.a(a);
        self.fill(&rim(0., 1.), DOWN.0, DOWN.1, &[(0., w(0.24)), (0.25, w(0.07)), (0.75, w(0.07)), (1., w(0.24))]);
    }
    /// Words whose letters stand on y.
    #[allow(clippy::too_many_arguments)]
    fn word(&mut self, s: &str, size: f32, weight: u16, em: Option<f32>, x: f32, y: f32, c: Colour) {
        let px = self.px(size);
        let f = Font { spacing: em.map_or(-0.065 * self.r.w / 100., |e| e * px), ..Font::new(px, weight) };
        // In a line four times as high as the letters they stand so far below its upper edge: 0.96875 up, 0.2412 down, in whole pixels.
        let k = self.c.scale();
        let (up, down) = ((px * k * 0.96875).round(), (px * k * 0.241_210_9).round());
        let from = up + ((px * k * 4. - up - down) / 2.).floor();
        let r = R::new(self.r.x + self.px(x) - self.r.w, self.r.y + self.px(y) - from / k, self.r.w * 2., px * 4.);
        self.c.text(s, &f, r, c, Align::Centre);
    }
}
fn draw(c: &mut Canvas, r: R, f: &Face, l: &Look) {
    let mut p = Pen { c, r };
    let accent = |k: f32, o: u32| Colour::hex(o).mix(l.accent.a(1.), k);
    // Dark, clear and tinted icons: the tones of on_glass() and tinted() in app/src/icons.rs.
    let ground = |p: &mut Pen, top: u32, low: u32| match l.style {
        IconStyle::Default => p.ground(Colour::hex(top), Colour::hex(low)),
        IconStyle::Dark => { let c = Colour::hex(0x1b1b1d); p.ground(c, c) }
        IconStyle::Clear => { let c = Colour::rgb(204, 207, 214).a(0.3); p.ground(c, c) }
        IconStyle::Tinted => { let c = accent(0.3, 0x121212); p.ground(c, c) }
    };
    let sign = match l.style { IconStyle::Clear => Some(Colour::WHITE), IconStyle::Tinted => Some(accent(0.42, 0xffffff)), _ => None };
    match f {
        Face::Apps => {
            ground(&mut p, 0xffffff, 0xececf0);
            for (i, dye) in DYES.iter().enumerate() {
                let r = p.at(18. + (i % 3) as f32 * 23., 18. + (i / 3) as f32 * 23., 18., 18.);
                let c = sign.map_or(Colour::hex(*dye), |s| if i % 2 == 1 { s.a(0.72) } else { s });
                let radius = p.px(5.2);
                p.c.fill(r, radius, c);
            }
            p.light();
        }
        Face::Date { week, day } => {
            ground(&mut p, 0xffffff, 0xf1f1f4);
            let dark = l.style == IconStyle::Dark;
            p.word(week, 19., 600, None, 50., 27., sign.unwrap_or(Colour::hex(if dark { 0xff5a52 } else { 0xf03a35 })));
            p.word(&day.to_string(), 56., 400, Some(-0.03), 49., 79., sign.unwrap_or(if dark { Colour::WHITE } else { Colour::hex(0x1d1d1f) }));
            p.light();
        }
        Face::Letter(name) => {
            let (a, b) = PAINTS[name.chars().map(|c| c as usize).sum::<usize>() % 5];
            p.ground(Colour::hex(a), Colour::hex(b));
            let first = name.trim().chars().next().unwrap_or('?').to_uppercase().to_string();
            p.word(&first, 52., 600, None, 50., 68.5, Colour::WHITE);
            p.light();
        }
        Face::Folder => {
            let h = Colour::hex;
            p.fill("M3 24Q3 15 12 15H33Q37 15 40 18L43 21Q45 23 49 23H88Q97 23 97 32V60H3Z", (0., 15.), (0., 60.), &[(0., h(0x4fb0ee)), (1., h(0x2f93dc))]);
            p.fill("M3 41Q3 33 11 33H89Q97 33 97 41V77Q97 87 87 87H13Q3 87 3 77Z", (0., 33.), (0., 87.), &[(0., h(0x8fd3fb)), (0.08, h(0x74c5f8)), (1., h(0x46a9ee))]);
            let (r, w) = (p.r, 1.2);
            p.c.svg_line("M4 40Q4.5 33.7 11 33.7H89Q95.5 33.7 96 40", 100., 100., r, w, Colour::WHITE.a(0.55));
        }
        // Frosted glass, as large as a tile: darker inside, light gathers at the bottom and along the sides. With something in it, it is a little smaller.
        Face::Bin { full } => {
            let (h, all, dark) = (|v, a| Colour::hex(v).a(a), p.r, l.style == IconStyle::Dark);
            // translate(5, 10) scale(.9)
            let tub = if *full { R::new(all.x + all.w * 0.05, all.y + all.h * 0.1, all.w * 0.9, all.h * 0.9) } else { all };
            p.r = tub;
            if dark { p.c.svg(LIP, 100., 100., tub, Colour::hex(0x34363d)); } else { p.fill(LIP, (0., 3.5), (0., 20.), &[(0., h(0x8a8d95, 0.9)), (1., h(0xa3a5ac, 0.8))]); }
            if *full {
                // translate(-7.5, 1.5) scale(1.15)
                let r = R::new(all.x - all.w * 0.075, all.y + all.h * 0.015, all.w * 1.15, all.h * 1.15);
                p.r = r;
                for (d, top, low) in PAPERS {
                    p.fill(d, (0., top), (0., low), &[(0., Colour::WHITE), (1., Colour::hex(0xd3d8e0))]);
                    p.c.svg_line(d, 100., 100., r, 0.8, Colour::hex(0xaab2bf));
                }
                p.c.svg_line(CREASES, 100., 100., r, 0.8, Colour::hex(0xaab2bf));
                p.r = tub;
            }
            let wall: &[(f32, Colour)] = if dark { &[(0., h(0x25272e, 0.94)), (0.86, h(0x292b32, 0.94)), (1., h(0x505156, 0.94))] } else { &[(0., h(0x8b9099, 0.74)), (0.5, h(0xa2a5ad, 0.74)), (0.84, h(0xcdced3, 0.86)), (1., h(0xe6e5e8, 0.95))] };
            p.fill(TUB, (0., 12.), (0., 98.5), wall);
            p.fill(TUB, (5., 0.), (95., 0.), &[(0., Colour::WHITE.a(0.4)), (0.09, Colour::WHITE.a(0.)), (0.91, Colour::WHITE.a(0.)), (1., Colour::WHITE.a(0.4))]);
            p.c.svg_line(LIP, 100., 100., tub, 2.8, Colour::hex(if dark { 0x7b7c82 } else { 0xdfdfe4 }));
        }
        Face::Shutter { ink, thin } => {
            let (a, b) = if *thin { (0.34 * 0.16, 0.14 * 0.16) } else { (0.34, 0.14) };
            p.ground(Colour::WHITE.a(a), Colour::WHITE.a(b));
            p.c.svg(&rim(-0.6, 1.2), 100., 100., p.r, Colour::WHITE.a(0.26));
            p.c.svg_line("M31 42.5 50 60.5 69 42.5", 100., 100., p.r, 5.5, *ink);
        }
    }
}

/// So many pixels lie around a tile that is `side` pixels wide: room for its shadow.
pub fn margin(side: u32) -> u32 { (side as f32 * 0.13).ceil() as u32 }
/// The picture of a tile that is `side` pixels wide, with `margin` around it. `scale`: of the screen, for the letters.
pub fn picture(f: &Face, l: &Look, side: u32, scale: f32) -> Image {
    let (m, n) = (margin(side), side + 2 * margin(side));
    let css = |v: u32| v as f32 / scale;
    let plain = render(css(n), css(n), scale, |c| draw(c, R::new(css(m), css(m), css(side), css(side)), f, l));
    if matches!(f, Face::Shutter { .. } | Face::Bin { .. }) { return plain; } // these cast no shadow
    render(css(n), css(n), scale, |c| {
        let (all, em) = (R::new(0., 0., css(n), css(n)), css(side));
        c.image_shadow(&plain, all, 0.053 * em, 0.0097 * em, Colour::BLACK.a(0.27));
        c.image(&plain, all, 1.);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const LOOK: Look = Look { style: IconStyle::Default, accent: Colour::hex(0x3478f6) };

    #[test]
    fn every_face_fills_a_tile_and_nothing_lies_beyond_the_shadow() {
        let faces = [Face::Apps, Face::Date { week: "Sat".into(), day: 26 }, Face::Bin { full: true }, Face::Bin { full: false }, Face::Folder, Face::Letter("Word".into()), Face::Shutter { ink: Colour::WHITE, thin: false }];
        for style in [IconStyle::Default, IconStyle::Dark, IconStyle::Clear, IconStyle::Tinted] {
            for f in &faces {
                let i = picture(f, &Look { style, ..LOOK }, 65, 1.5);
                assert_eq!((i.w(), i.h()), (65 + 2 * 9, 65 + 2 * 9));
                assert!(i.pixel(41, 55)[3] > 20, "{f:?} {style:?}");
                assert_eq!(i.pixel(0, 0)[3], 0);
            }
        }
        // Tinted: the tile has the colour of the accent, not a colour of its own.
        let p = picture(&Face::Apps, &Look { style: IconStyle::Tinted, ..LOOK }, 100, 1.).pixel(13 + 50, 13 + 8);
        assert!(p[2] > p[0] + 20, "{p:?}");
    }
    #[test]
    fn the_same_name_has_the_same_colour() {
        let (a, b) = (picture(&Face::Letter("Notes".into()), &LOOK, 40, 1.), picture(&Face::Letter("Notes".into()), &LOOK, 40, 1.));
        assert_eq!(a.bits(), b.bits());
        assert!(picture(&Face::Letter("  ".into()), &LOOK, 40, 1.).w() > 0);
    }
}
