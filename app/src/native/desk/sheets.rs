//! The small sheets over the desktop: a sentence about what did not work, and the view options. Only how they look and where their parts are; ui/desktop.css.
use super::{look::Look, places::sort_label};
use vt_draw::{Align, Canvas, Colour, Font, Image, R};

/// Room around a sheet for its shadow.
pub const RIM: f32 = 44.;
/// `paper`: the blurred wallpaper and the screen that it covers, seen from the corner of the window. None: the sheet is opaque.
pub struct Paper<'a> { pub image: Option<&'a Image>, pub screen: R }
#[derive(Clone, Copy)]
pub struct Tones { pub ink: Colour, pub ink2: Colour, pub fill: Colour, pub hover: Colour, stroke: Colour, sheen: Colour, ground: Colour, deep: f32, near: f32 }
impl Tones {
    pub fn of(l: &Look, solid: bool) -> Tones {
        let (w, b) = (Colour::WHITE, Colour::BLACK);
        if let Some((canvas, text, _)) = l.forced { return Tones { ink: text, ink2: text, fill: canvas, hover: canvas, stroke: text, sheen: Colour::CLEAR, ground: canvas, deep: 0., near: 0. }; }
        if l.dark { return Tones { ink: w, ink2: w.a(0.82), fill: w.a(0.11), hover: w.a(0.18), stroke: w.a(0.14), sheen: w.a(0.16), ground: Colour::hex(0x2c2c2c), deep: 0.42, near: 0.2 }; }
        let ink = Colour::hex(0x15141a);
        let t = Tones { ink, ink2: ink.a(0.78), fill: w.a(0.4), hover: w.a(0.62), stroke: b.a(0.1), sheen: w.a(0.6), ground: Colour::hex(0xf7f7f7), deep: 0.26, near: 0.1 };
        if solid { Tones { fill: b.a(0.05), hover: b.a(0.09), sheen: Colour::CLEAR, ..t } } else { t }
    }
}
/// `box`: the view options have a dark rim and a light one inside, a sentence only its line.
fn plate(c: &mut Canvas, r: R, radius: f32, p: &Paper, t: &Tones, l: &Look, box_: bool) {
    if l.forced.is_some() { c.fill(r, radius, t.ground); return c.stroke(r, radius, 1., t.stroke); }
    let b = Colour::BLACK;
    c.shadow(r, radius, 6., 1., b.a(t.near));
    c.shadow_spread(r, radius, 30., 10., -4., b.a(t.deep));
    c.fill(r, radius, t.ground);
    if let Some(i) = p.image { c.image_window(i, p.screen, r, radius, 0.3); }
    if box_ { c.stroke_out(r, radius, 0.5, b.a(0.22)); c.stroke(r, radius, 0.5, t.sheen); } else { c.stroke_out(r, radius, 0.5, t.stroke); }
}

// ---------- a sentence ----------
const SAID: Font = Font::new(13., 500).line(16.);
/// Its size for a screen that is so wide.
pub fn say_size(c: &Canvas, text: &str, screen_w: f32) -> (f32, f32) {
    let most = (screen_w * 0.9).min(560.) - 32.;
    let wide = c.measure(text, &SAID);
    if wide <= most { (wide + 32., 36.) } else { (most + 32., c.broken(text, &SAID, most, 9).len() as f32 * 16. + 20.) }
}
pub fn say(c: &mut Canvas, r: R, text: &str, p: &Paper, l: &Look, solid: bool) {
    let t = Tones::of(l, solid);
    plate(c, r, 14., p, &t, l, false);
    c.lines(text, &SAID, R::new(r.x + 16., r.y + 10., r.w - 32. + 0.5, r.h - 20.), t.ink, Align::Centre, 9);
}

// ---------- the view options ----------
pub const WIDE: f32 = 268.;
pub const HIGH: f32 = 146.67;
pub const LEAST: i32 = 32;
pub const MOST: i32 = 128;
const STEP: i32 = 8;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part { Close, Size, Sort }
/// What the sheet shows. `on`: under the mouse; `keys`: where the keys go, seen only when they were used.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Options { pub icon: i32, pub sort: String, pub on: Option<Part>, pub keys: Option<Part>, pub seen: bool, pub solid: bool }
fn head(r: R) -> R { R { h: 38., ..r } }
fn close_at(r: R) -> R { R::new(r.x + 8., r.y + 7., 24., 24.) }
fn size_at(r: R) -> R { R::new(r.x + 16., r.y + 72.67, r.w - 32., 20.) }
fn pick_at(c: &Canvas, r: R) -> R { let x = r.x + 26. + first(c); R::new(x, r.y + 106.67, r.right() - 16. - x, 24.) }
/// The first column is as wide as its longest word.
fn first(c: &Canvas) -> f32 { let f = Font::new(13., 600); c.measure("Icon size:", &f).max(c.measure("Sort by:", &f)) }
pub fn part_at(c: &Canvas, r: R, x: f32, y: f32) -> Option<Part> {
    [(close_at(r), Part::Close), (size_at(r).inset(-2.), Part::Size), (pick_at(c, r), Part::Sort)].into_iter().find(|p| p.0.has(x, y)).map(|p| p.1)
}
/// The menu hangs under this.
pub fn pick_place(c: &Canvas, r: R) -> R { pick_at(c, r) }
pub fn close_place(r: R) -> R { close_at(r) }
pub fn size_place(r: R) -> R { size_at(r) }
/// The size that a point of the slider means.
pub fn size_of(r: R, x: f32) -> i32 { let s = size_at(r); let k = ((x - s.x - 8.) / (s.w - 16.)).clamp(0., 1.); LEAST + ((k * (MOST - LEAST) as f32) / STEP as f32).round() as i32 * STEP }
/// Of the keys: left and down are smaller. None: not a key of the slider.
pub fn size_by(icon: i32, vk: u16) -> Option<i32> {
    let to = match vk { 0x25 | 0x28 => icon - STEP, 0x26 | 0x27 => icon + STEP, 0x21 => icon + 2 * STEP, 0x22 => icon - 2 * STEP, 0x24 => LEAST, 0x23 => MOST, _ => return None };
    Some((((to - LEAST) as f32 / STEP as f32).round() as i32 * STEP + LEAST).clamp(LEAST, MOST))
}

pub fn options(c: &mut Canvas, r: R, o: &Options, p: &Paper, l: &Look) {
    let t = Tones::of(l, o.solid);
    plate(c, r, 16., p, &t, l, true);
    c.save();
    c.crisp(true);
    let (tint, high) = l.forced.map_or((l.tint, l.tint), |f| (f.2, f.2));
    let ring = |c: &mut Canvas, r: R, radius: f32, by: f32| c.stroke_out(r.inset(-by), radius, (3. * c.scale()).floor() / c.scale(), high.a(if l.forced.is_some() { 1. } else { 0.6 }));
    let x = close_at(r);
    c.fill(x, 12., if o.on == Some(Part::Close) { t.hover } else { t.fill });
    c.symbol("close", 10., x.x + 12., x.y + 12., t.ink);
    if o.seen && o.keys == Some(Part::Close) { ring(c, x, 13., 1.); }
    c.text("Desktop", &Font::new(13., 700), R::new(r.x + 32., r.y + 11., r.w - 64., 16.), t.ink, Align::Centre);
    let hair = 1. / c.scale() * c.scale().floor();
    c.fill(R::new(r.x, head(r).bottom(), r.w, hair), 0., t.stroke);
    let bold = Font::new(13., 600);
    let y = head(r).bottom() + hair + 12.;
    c.text("Icon size:", &bold, R::new(r.x + 16., y, 120., 16.), t.ink, Align::Left);
    c.text(&format!("{0} \u{d7} {0}", o.icon), &Font::new(13., 400).tabular(), R::new(pick_at(c, r).x, y, 150., 16.), t.ink2, Align::Left);
    slider(c, R { y: y + 22., ..size_at(r) }, (o.icon - LEAST) as f32 / (MOST - LEAST) as f32, tint);
    if o.seen && o.keys == Some(Part::Size) { ring(c, R { y: y + 22., ..size_at(r) }, 6., 2.); }
    c.text("Sort by:", &bold, R::new(r.x + 16., y + 60., 120., 16.), t.ink, Align::Left);
    let b = R { y: y + 56., ..pick_at(c, r) };
    c.fill(b, 8., t.hover);
    c.text(sort_label(&o.sort), &Font::new(13., 500).em(0.), R::new(b.x + 8., b.y + 4., b.w - 30., 16.), t.ink, Align::Left);
    c.symbol("chevron", 9., b.right() - 12.5, b.y + 12., t.ink);
    if o.seen && o.keys == Some(Part::Sort) { ring(c, b, 9., 1.); }
    c.restore();
}
/// `<input type="range">` with an accent colour, as the browser draws it, in both themes.
fn slider(c: &mut Canvas, r: R, k: f32, tint: Colour) {
    let px = 1. / c.scale();
    let whole = c.snap(R::new(r.x, r.y + 6., r.w, 8.));
    let (track, mid) = (R { x: whole.x + px, w: whole.w - 2. * px, ..whole }, whole.x + 8. + (whole.w - 16.) * k);
    c.crisp(false);
    c.fill(track, 4., Colour::hex(0xefefef));
    c.save();
    c.clip(R { w: mid - track.x, ..track }, 0.);
    c.fill(track, 4., tint);
    c.restore();
    c.stroke(track, 4., px, Colour::hex(0x767676).a(0.5));
    c.circle(mid, track.y + 4., 7.75, tint);
    c.crisp(true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use vt_draw::render;

    #[test]
    fn the_slider_goes_in_steps() {
        let r = R::new(0., 0., WIDE, HIGH);
        assert_eq!((size_of(r, 0.), size_of(r, 300.), size_of(r, WIDE / 2.), size_of(r, 98.)), (32, 128, 80, 64));
        assert_eq!((size_by(64, 0x25), size_by(64, 0x27), size_by(32, 0x25), size_by(64, 0x23), size_by(64, 0x41)), (Some(56), Some(72), Some(32), Some(128), None));
        render(10., 10., 1.5, |c| assert_eq!((part_at(c, r, 20., 19.), part_at(c, r, 100., 80.), part_at(c, r, 200., 118.), part_at(c, r, 30., 118.)), (Some(Part::Close), Some(Part::Size), Some(Part::Sort), None)));
    }
    #[test]
    #[ignore = "needs the pictures of the page: DESK_LOOK2=<folder>"]
    fn beside_the_page() {
        let dir = std::env::var("DESK_LOOK2").unwrap();
        for n in ["opt-dark", "opt-light", "opt-solid", "say-dark", "say-light"] {
            let v: Value = serde_json::from_slice(&std::fs::read(format!("{dir}/{n}.json")).unwrap()).unwrap();
            let open = |f: String| Image::decode(&std::fs::read(f).unwrap()).unwrap();
            let (web, bg, k) = (open(format!("{dir}/{n}.png")), open(format!("{dir}/{n}-bg.png")), 1.5);
            let (w, h) = (bg.w() as f32 / k, bg.h() as f32 / k);
            let soft = v["soft"].as_str().map(|s| Image::decode(&super::super::look_tests::base64(s.split_once(',').unwrap().1)).unwrap());
            let rgb = |v: &Value| { let l: Vec<u8> = v.as_str().unwrap().split_whitespace().map(|n| n.parse().unwrap()).collect(); Colour::rgb(l[0], l[1], l[2]) };
            let look = Look { lit: rgb(&v["lit"]), tint: rgb(&v["tint"]), dark: v["theme"] == "dark", forced: None };
            let solid = v["skin"] == "solid";
            let paper = Paper { image: soft.as_ref().filter(|_| !solid), screen: R::new(0., 0., w, h) };
            let ours = render(w, h, k, |c| {
                c.image(&bg, R::new(0., 0., w, h), 1.);
                let at = |v: &Value| R::new(v[0].as_f64().unwrap() as f32, v[1].as_f64().unwrap() as f32, v[2].as_f64().unwrap() as f32, v[3].as_f64().unwrap() as f32);
                if let Some(o) = v["options"].as_object() {
                    let r = at(&o["at"]);
                    let sort = super::super::places::SORTS.iter().find(|s| s.1 == o["sort"]).unwrap().0;
                    assert!((r.w - WIDE).abs() < 0.1 && (r.h - HIGH).abs() < 0.1 && (pick_at(c, r).x - at(&o["pick"]).x).abs() < 0.2 && (size_at(r).y - at(&o["size"]).y).abs() < 0.1, "{:?} {:?}", pick_at(c, r), o["pick"]);
                    options(c, r, &Options { icon: o["value"].as_str().unwrap().parse().unwrap(), sort: sort.into(), keys: Some(Part::Size), seen: n == "opt-dark", solid, ..Options::default() }, &paper, &look);
                }
                if let Some(o) = v["say"].as_object() {
                    let (r, text) = (at(&o["at"]), o["text"].as_str().unwrap());
                    let s = say_size(c, text, w);
                    println!("{n}: {s:?}, page {} {}", r.w, r.h);
                    say(c, r, text, &paper, &look, solid);
                }
            });
            ours.save_png(format!("{dir}/{n}-ours.png")).unwrap();
            let mut diff = vec![0u8; (web.w() * web.h() * 4) as usize];
            let (mut most, mut over) = (0, 0);
            for y in 0..web.h() { for x in 0..web.w() { let (a, b) = (web.pixel(x, y), ours.pixel(x, y)); let d = (0..3).map(|i| u32::from(a[i].abs_diff(b[i]))).max().unwrap(); most = most.max(d); if d > 12 { over += 1; } let i = ((y * web.w() + x) * 4) as usize; let g = (d * 6).min(255) as u8; diff[i..i + 4].copy_from_slice(&[g, g, g, 255]); } }
            Image::from_rgba(web.w(), web.h(), &diff).save_png(format!("{dir}/{n}-diff.png")).unwrap();
            println!("{n}: most {most}, over 12: {over}");
        }
    }
}
