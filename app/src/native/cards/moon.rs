//! Moon: as it stands in the sky now, drawn by ourselves, and when it is full. The moments come from "Astronomical Algorithms" by Jean Meeus.
use super::{kit::*, when::{self, DAY}};
use std::cell::OnceCell;
use vt_draw::{Canvas, Colour, Cut, Font, Image, Name, Role, R};

const HOUR: i64 = 3_600_000;

// ---------- where it stands ----------
fn sin(deg: f64) -> f64 { deg.to_radians().sin() }
fn cos(deg: f64) -> f64 { deg.to_radians().cos() }
/// Unix ms of a day of astronomers. Their clock is about 70 seconds ahead of ours in these years.
fn ms_of(jde: f64) -> i64 { ((jde - 2_440_587.5) * DAY as f64) as i64 - 70_000 }
/// Centuries since 2000.
fn centuries(ms: i64) -> f64 { ((ms + 70_000) as f64 / DAY as f64 + 2_440_587.5 - 2_451_545.) / 36_525. }
/// The moment of the quarter number n: 0 is the new moon of January 2000, 1 its first quarter, 2 full, 3 the last quarter, 4 new again (chapter 49).
fn quarter(n: i64) -> i64 {
    let k = n as f64 / 4.;
    let t = k / 1236.85;
    let e = 1. - 0.002_516 * t - 0.000_007_4 * t * t;
    let sun = 2.5534 + 29.105_356_7 * k - 0.000_001_4 * t * t;
    let moon = 201.5643 + 385.816_935_28 * k + 0.010_758_2 * t * t;
    let f = 160.7108 + 390.670_502_84 * k - 0.001_611_8 * t * t;
    let node = 124.7746 - 1.563_755_88 * k;
    let mean = 2_451_550.097_66 + 29.530_588_861 * k + 0.000_154_37 * t * t;
    let off = if n % 2 == 0 {
        let c: [f64; 6] = if n.rem_euclid(4) == 0 { [-0.4072, 0.17241, 0.01608, 0.01039, 0.00739, -0.00514] } else { [-0.40614, 0.17302, 0.01614, 0.01043, 0.00734, -0.00515] };
        c[0] * sin(moon) + c[1] * e * sin(sun) + c[2] * sin(2. * moon) + c[3] * sin(2. * f) + c[4] * e * sin(moon - sun) + c[5] * e * sin(moon + sun)
            + 0.00208 * e * e * sin(2. * sun) - 0.00111 * sin(moon - 2. * f) - 0.00057 * sin(moon + 2. * f) + 0.00056 * e * sin(2. * moon + sun)
            - 0.00042 * sin(3. * moon) + 0.00042 * e * sin(sun + 2. * f) + 0.00038 * e * sin(sun - 2. * f) - 0.00024 * e * sin(2. * moon - sun) - 0.00017 * sin(node)
    } else {
        let w = 0.00306 - 0.00038 * e * cos(sun) + 0.00026 * cos(moon) - 0.00002 * cos(moon - sun) + 0.00002 * cos(moon + sun) + 0.00002 * cos(2. * f);
        -0.62801 * sin(moon) + 0.17172 * e * sin(sun) - 0.01183 * e * sin(moon + sun) + 0.00862 * sin(2. * moon) + 0.00804 * sin(2. * f) + 0.00454 * e * sin(moon - sun)
            + 0.00204 * e * e * sin(2. * sun) - 0.0018 * sin(moon - 2. * f) - 0.0007 * sin(moon + 2. * f) - 0.0004 * sin(3. * moon) - 0.00034 * e * sin(2. * moon - sun)
            + 0.00032 * e * sin(sun + 2. * f) + 0.00032 * e * sin(sun - 2. * f) - 0.00028 * e * e * sin(moon + 2. * sun) + 0.00027 * e * sin(2. * moon + sun) - 0.00017 * sin(node)
            + if n.rem_euclid(4) == 1 { w } else { -w }
    };
    ms_of(mean + off)
}
/// The number of the last quarter at or before a moment.
fn last_quarter(ms: i64) -> i64 {
    let mut n = ((ms - quarter(0)) as f64 / DAY as f64 / 29.530_588_861 * 4.).floor() as i64 + 2;
    while quarter(n) > ms { n -= 1; }
    n
}
/// How far it has gone on its round as we see it, in degrees: 0 new, 180 full (chapter 48).
fn age(ms: i64) -> f64 {
    let t = centuries(ms);
    let d = 297.850_192_1 + 445_267.111_403_4 * t - 0.001_881_9 * t * t;
    let sun = 357.529_109_2 + 35_999.050_290_9 * t;
    let moon = 134.963_396_4 + 477_198.867_505_5 * t + 0.008_741_4 * t * t;
    (d + 6.289 * sin(moon) - 2.1 * sin(sun) + 1.274 * sin(2. * d - moon) + 0.658 * sin(2. * d) + 0.214 * sin(2. * moon) + 0.11 * sin(d)).rem_euclid(360.)
}
/// The part of the disc that is lit, 0 to 1.
fn lit(age: f64) -> f64 { (1. - cos(age)) / 2. }

#[derive(Clone, Copy, Debug, PartialEq)]
struct Told { name: &'static str, age: f64, /** days of the calendar until it is full */ full: i64 }
impl Told {
    /// `day`: of the calendar here. The four turns have their names only on the day on which they happen.
    fn of(ms: i64, day: i64) -> Told {
        let last = last_quarter(ms);
        let on = |n: i64| when::local(quarter(n)).day();
        let name = match [last, last + 1].into_iter().find(|n| on(*n) == day) {
            Some(n) => ["New Moon", "First Quarter", "Full Moon", "Last Quarter"][n.rem_euclid(4) as usize],
            None => ["Waxing Crescent", "Waxing Gibbous", "Waning Gibbous", "Waning Crescent"][last.rem_euclid(4) as usize],
        };
        let full = (last - 3..last + 8).filter(|n| n.rem_euclid(4) == 2).map(|n| on(n) - day).find(|d| *d >= 0).unwrap_or(0);
        Told { name, age: age(ms), full }
    }
    fn share(&self) -> String { format!("{}% lit", (lit(self.age) * 100.).round()) }
    fn when(&self) -> String { match self.full { 0 => "Full moon tonight".into(), 1 => "Full moon tomorrow".into(), n => format!("Full moon in {n} days") } }
}

// ---------- how it looks ----------
fn soft(a: f32, b: f32, v: f32) -> f32 { let t = ((v - a) / (b - a)).clamp(0., 1.); t * t * (3. - 2. * t) }
/// Uneven but always the same, 0 to 1.
fn grain(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77);
    h = (h ^ h >> 15).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ h >> 12).wrapping_mul(0x297a_2d39);
    ((h ^ h >> 15) & 0xffff) as f32 / 65_535.
}
fn cloud(x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (u, v) = (soft(0., 1., x - ix), soft(0., 1., y - iy));
    let g = |i: i32, j: i32| grain(ix as i32 + i, iy as i32 + j);
    let (a, b) = (g(0, 0) + (g(1, 0) - g(0, 0)) * u, g(0, 1) + (g(1, 1) - g(0, 1)) * u);
    a + (b - a) * v
}
/// The dark plains, as we draw them: x, y, half width, half height, how dark. The disc reaches from -1 to 1.
const PLAINS: [(f32, f32, f32, f32, f32); 11] = [
    (-0.30, -0.42, 0.34, 0.28, 0.9), (-0.64, -0.04, 0.24, 0.38, 0.75), (-0.38, 0.06, 0.24, 0.17, 0.5), (0.16, -0.36, 0.22, 0.19, 0.85), (0.38, -0.1, 0.27, 0.2, 0.9),
    (0.57, 0.17, 0.16, 0.2, 0.65), (0.73, -0.28, 0.1, 0.13, 0.75), (0.34, 0.2, 0.14, 0.13, 0.45), (-0.2, 0.37, 0.24, 0.16, 0.55), (-0.5, 0.42, 0.15, 0.14, 0.6), (0.0, -0.7, 0.4, 0.09, 0.2),
];
/// Young craters with bright dust around them: x, y, how wide, how bright.
const CRATERS: [(f32, f32, f32, f32); 4] = [(-0.1, 0.68, 0.16, 0.5), (-0.33, -0.1, 0.07, 0.4), (-0.63, -0.26, 0.05, 0.4), (0.6, 0.5, 0.06, 0.25)];
/// How bright the ground is at a place, about 0.6 to 1.
fn ground(x: f32, y: f32) -> f32 {
    let (wx, wy) = (x + (cloud(x * 4. + 7., y * 4. + 3.) - 0.5) * 0.15 + (cloud(x * 10., y * 10. + 40.) - 0.5) * 0.06, y + (cloud(x * 4. + 31., y * 4. + 17.) - 0.5) * 0.15 + (cloud(x * 10. + 60., y * 10.) - 0.5) * 0.06);
    let mut bright = 1.;
    for (px, py, rx, ry, k) in PLAINS { bright *= 1. - k * (1. - soft(0.3, 1.35, ((wx - px) / rx).hypot((wy - py) / ry))); }
    let mut v = 0.69 + 0.29 * bright + (cloud(x * 11. + 5., y * 11.) - 0.5) * 0.07 + (cloud(x * 25., y * 25. + 9.) - 0.5) * 0.04;
    for (px, py, w, k) in CRATERS { let d = (x - px).hypot(y - py) / w; v += k * 0.22 * (-d * d * 1.6).exp(); }
    v
}
/// The moon, `n` pixels wide with a clear rim of one. What the sun does not reach is half clear, so it fits on any ground. In the south one looks at it
/// from the other side: everything is turned by half a round.
fn globe(n: u32, age: f64, south: bool) -> Image {
    const LIGHT: [f32; 3] = [1., 0.965, 0.89];
    const EARTH: [f32; 3] = [0.24, 0.29, 0.46];
    let (r, turn) = (n as f32 / 2. - 1., if south { -1. } else { 1. });
    let (s, c) = (sin(age) as f32, cos(age) as f32);
    // The light of the earth is strongest when the moon is new.
    let ash = 0.42 + 0.12 * (1. + c) / 2.;
    let mut bits = Vec::with_capacity((n * n * 4) as usize);
    for j in 0..n { for i in 0..n {
        let (x, y) = ((i as f32 + 0.5 - n as f32 / 2.) / r * turn, (j as f32 + 0.5 - n as f32 / 2.) / r * turn);
        let d = x.hypot(y);
        let cover = ((1. - d) * r + 0.5).clamp(0., 1.);
        if cover <= 0. { bits.extend_from_slice(&[0; 4]); continue; }
        let z = (1. - d * d).max(0.).sqrt();
        // How high the sun stands at this place of the moon: where it is 0 runs the edge of the shadow, half an ellipse.
        let sun = x * s - z * c;
        let day = soft(-0.03, 0.16, sun);
        let g = ground(x, y);
        let shine = g * (0.8 + 0.2 * sun.max(0.).sqrt()) * (0.84 + 0.16 * z);
        let night = 0.72 + 0.28 * g + 0.35 * d.powi(8);
        let alpha = day + (1. - day) * ash;
        let tone = |k: usize| ((LIGHT[k] * shine * day + EARTH[k] * night * (1. - day) * ash).min(alpha) * cover * 255. + 0.5) as u8;
        bits.extend_from_slice(&[tone(2), tone(1), tone(0), (alpha * cover * 255. + 0.5) as u8]);
    } }
    Image::from_bgra(n, n, bits)
}
fn grey(i: &Image) -> Image {
    let bits = i.bits().as_chunks::<4>().0.iter().flat_map(|p| { let v = (0.0722 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.2126 * p[2] as f32).round() as u8; [v, v, v, p[3]] }).collect();
    Image::from_bgra(i.w(), i.h(), bits)
}
/// A few stars of the night sky, not near the moon or the words: x, y (parts of the card), half width, how bright.
const STARS_S: [(f32, f32, f32, f32); 9] = [(0.12, 0.15, 0.7, 0.5), (0.2, 0.42, 0.5, 0.35), (0.09, 0.6, 0.6, 0.4), (0.86, 0.11, 0.6, 0.45), (0.92, 0.33, 0.5, 0.35), (0.83, 0.56, 0.75, 0.5), (0.3, 0.07, 0.45, 0.3), (0.94, 0.66, 0.45, 0.3), (0.67, 0.06, 0.45, 0.35)];
const STARS_M: [(f32, f32, f32, f32); 12] = [(0.045, 0.14, 0.7, 0.5), (0.03, 0.55, 0.5, 0.35), (0.06, 0.88, 0.6, 0.4), (0.42, 0.09, 0.5, 0.35), (0.4, 0.93, 0.6, 0.4), (0.44, 0.5, 0.45, 0.3), (0.57, 0.07, 0.6, 0.4), (0.72, 0.1, 0.45, 0.3), (0.95, 0.09, 0.7, 0.5), (0.9, 0.36, 0.55, 0.4), (0.965, 0.52, 0.5, 0.35), (0.25, 0.05, 0.5, 0.35)];

// ---------- the card ----------
/// A picture and the same without colours for clear glass, made when it is needed.
struct Drawn { own: Image, grey: OnceCell<Image> }
impl Drawn {
    fn new(own: Image) -> Drawn { Drawn { own, grey: OnceCell::new() } }
    fn of(&self, l: &Look) -> &Image { if l.mono { self.grey.get_or_init(|| grey(&self.own)) } else { &self.own } }
}
#[derive(Default)]
pub struct Moon {
    /// What the pictures show: hour, day, size, scale, half of the earth.
    made: u64, told: Option<Told>, big: Option<Drawn>,
    /// The next seven nights.
    nights: Vec<Drawn>,
}
/// Of the small moons: how wide, and from one to the next.
const SMALL: f32 = 17.;
const STEP: f32 = 25.;
const ROW: R = R::new(160., 103., 6. * STEP + SMALL, SMALL);
impl Moon {
    fn place(x: &Ctx) -> R { if x.size() == "m" { R::new(22., 24., 116., 116.) } else { R::new(39., 15., 86., 86.) } }
    fn state(x: &Ctx) -> u64 { hash(&(x.now.ms.div_euclid(HOUR), x.now.t.day(), x.size(), x.scale.to_bits(), Moon::south(x))) }
    fn south(x: &Ctx) -> bool { x.d.settings.weather_place.as_ref().is_some_and(|p| p.lat < 0.) }
    fn sky(x: &Ctx, l: &Look) -> bool { !l.mono && l.forced.is_none() && x.word("colour") != "plain" }
    fn told(&self, x: &Ctx) -> Told { self.told.unwrap_or_else(|| Told::of(x.now.ms, x.now.t.day())) }
    /// Ten in the evening, so many days from now.
    fn evening(x: &Ctx, n: i64) -> i64 { when::midnight(&x.now.t, n) + 22 * HOUR }
}
/// A picture in its own size, its corner on a whole pixel: copied as it is.
fn lay(c: &mut Canvas, i: &Image, r: R) { let p = c.snap(r); c.image(i, R::new(p.x, p.y, i.w() as f32 / c.scale(), i.h() as f32 / c.scale()), 1.); }
impl Card for Moon {
    fn hear(&mut self, x: &Ctx) {
        let state = Moon::state(x);
        if self.told.is_some() && self.made == state { return; }
        let (told, south) = (Told::of(x.now.ms, x.now.t.day()), Moon::south(x));
        let px = |css: f32| (css * x.scale).round().max(8.) as u32;
        self.big = Some(Drawn::new(globe(px(Moon::place(x).w), told.age, south)));
        self.nights = if x.size() == "m" { (1..8).map(|n| Drawn::new(globe(px(SMALL), age(Moon::evening(x, n)), south))).collect() } else { vec![] };
        (self.made, self.told) = (state, Some(told));
    }
    fn dress(&self, x: &Ctx, l: &mut Look) {
        if !Moon::sky(x, l) { return; }
        let ink = Colour::hex(0xf4f0e6);
        (l.plate, l.ink, l.ink2, l.red, l.line, l.fill, l.dark) = (Colour::hex(0x161c40), ink, Colour::hex(0xbcc1de), Colour::hex(0xf0d9a4), ink.a(0.12), ink.a(0.08), true);
    }
    fn ground(&self, x: &Ctx, l: &Look) -> Ground { if Moon::sky(x, l) { Ground::Down(Colour::hex(0x0d1230), Colour::hex(0x27305c)) } else { Ground::Plate(l.plate) } }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) {
        let (told, wide, b) = (self.told(x), x.size() == "m", Moon::place(x));
        let (cx, cy) = b.mid();
        if Moon::sky(x, l) {
            let ((w, h), stars) = (super::board::css(x.size()), if wide { &STARS_M[..] } else { &STARS_S[..] });
            for (sx, sy, r, k) in stars { c.circle(sx * w, sy * h, *r, l.ink.a(*k)); }
            // The more of it is lit, the more the air around it shines.
            let (far, k) = (b.w * 0.82, Colour::hex(0xdfe3ff).a(0.05 + 0.13 * lit(told.age) as f32));
            c.glow(R::new(cx - far, cy - far, 2. * far, 2. * far), far, cx, cy, far, far, &[(0., k), (0.58, k), (1., k.a(0.))]);
        }
        if let Some(i) = &self.big { lay(c, i.of(l), b); }
        if !wide {
            mid(c, told.name, Font::new(15., 700).cut(Cut::Serif), 8., 109., 148., 20., l.ink);
            mid(c, &told.when(), f(11., 500), 10., 130., 144., 15., l.ink2);
            return;
        }
        t(c, told.name, Font::new(20., 700).cut(Cut::Serif), 160., 23., 172., 26., l.ink);
        t(c, &told.share(), f(12., 500), 160., 51., 168., 16., l.ink2);
        t(c, &told.when(), f(12., 500), 160., 68., 168., 16., l.ink2);
        for (n, i) in self.nights.iter().enumerate() {
            let left = ROW.x + n as f32 * STEP;
            lay(c, i.of(l), R::new(left, ROW.y, SMALL, SMALL));
            let day = when::DAYS[when::weekday(x.now.t.day() + 1 + n as i64)];
            mid(c, &day[..1], f(11., 500), left - 4., ROW.bottom() + 5., SMALL + 8., 14., l.ink2);
        }
    }
    fn key(&self, x: &Ctx) -> u64 { hash(&(Moon::state(x), self.made, x.word("colour"))) }
    /// The next hour, or the next day of the calendar: they do not fall together in every zone.
    fn next(&self, x: &Ctx) -> Option<i64> { Some(((x.now.ms.div_euclid(HOUR) + 1) * HOUR).min(when::midnight(&x.now.t, 1)).max(x.now.ms + 1000)) }
    fn names(&self, x: &Ctx) -> Vec<Name> {
        let told = self.told(x);
        let moon = say("moon", Role::Image, Moon::place(x), format!("The moon, {}", told.share()));
        if x.size() != "m" { return vec![moon, words(R::new(8., 109., 148., 20.), told.name), words(R::new(10., 130., 144., 15.), told.when())]; }
        let share = |n: i64| (lit(age(Moon::evening(x, n))) * 100.).round();
        vec![moon, words(R::new(160., 23., 172., 26.), told.name), words(R::new(160., 51., 168., 16.), told.share()), words(R::new(160., 68., 168., 16.), told.when()),
            say("nights", Role::Image, R { h: SMALL + 19., ..ROW }, format!("The next seven nights: from {}% lit tomorrow to {}% on {}", share(1), share(7), when::DAYS[when::weekday(x.now.t.day() + 7)]))]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::when::{number, Wall, MIN};
    fn utc(y: i32, m: u32, d: u32, h: u32, min: u32) -> i64 { Wall { y, m, d, h, min, s: 0 }.flat() }
    #[test]
    fn full_and_new_moons_of_the_almanac() {
        for (want, kind) in [(utc(2026, 1, 3, 10, 3), 2), (utc(2026, 12, 24, 1, 28), 2), (utc(2027, 1, 22, 12, 17), 2), (utc(2027, 1, 7, 20, 24), 0)] {
            let near = (0..3).map(|i| last_quarter(want + 5 * HOUR) - 1 + i).find(|n| n.rem_euclid(4) == kind).map(quarter).unwrap();
            println!("{:?}: {} min off", Wall::of(want), (near - want) / MIN);
            assert!((near - want).abs() < 10 * MIN, "{} min off", (near - want) / MIN);
            let part = lit(age(want));
            assert!(if kind == 0 { part < 0.03 } else { part > 0.97 }, "{part}");
        }
    }
    /// Both ways to count must agree, or the picture would not fit to the name.
    #[test]
    fn the_picture_and_the_name_agree() {
        for n in 1300..1400 { let far = (age(quarter(n)) - 90. * n.rem_euclid(4) as f64 + 180.).rem_euclid(360.) - 180.; assert!(far.abs() < 1.2, "{n}: {far}"); }
    }
    #[test]
    fn eight_names_in_the_right_order() {
        let order = ["New Moon", "Waxing Crescent", "First Quarter", "Waxing Gibbous", "Full Moon", "Waning Gibbous", "Last Quarter", "Waning Crescent"];
        let first = when::local(quarter(last_quarter(utc(2026, 12, 12, 12, 0)) & !3)).day();
        let mut seen: Vec<&str> = vec![];
        for day in first..first + 29 {
            let (y, m, d) = when::date(day);
            let of = |h| Told::of(when::moment(&Wall { y, m, d, h, ..Default::default() }), day).name;
            assert!(of(0) == of(12) && of(12) == of(23) , "one name on one day");
            if seen.last() != Some(&of(12)) { seen.push(of(12)); } else { assert!(of(12).contains("ing "), "{} is only one day", of(12)); }
        }
        assert_eq!(seen, order);
    }
    #[test]
    fn days_until_it_is_full() {
        let full = when::local(utc(2027, 1, 22, 12, 17));
        let at = |back: i64| { let day = full.day() - back; let (y, m, d) = when::date(day); Told::of(when::moment(&Wall { y, m, d, h: 20, ..Default::default() }), day) };
        assert_eq!((at(6).when(), at(1).when(), at(0).when()), ("Full moon in 6 days".into(), "Full moon tomorrow".into(), "Full moon tonight".into()));
        assert_eq!((at(0).name, at(1).name), ("Full Moon", "Waxing Gibbous"));
        assert!(at(-1).full >= 28 && at(-1).name == "Waning Gibbous");
        assert_eq!(number(2027, 1, 22), full.day());
    }
    #[test]
    fn the_right_side_is_lit() {
        let side = |age, south| { let i = globe(40, age, south); (i.pixel(6, 20)[3] > 250, i.pixel(33, 20)[3] > 250) };
        assert_eq!((side(90., false), side(270., false), side(90., true), side(180., false), side(0., false)), ((false, true), (true, false), (true, false), (true, true), (false, false)));
    }
}
