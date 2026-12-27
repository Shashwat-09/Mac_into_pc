//! Daylight: the way of the sun today at the user's place, under a sky that has the colours of its height. Sunrise and sunset are our own arithmetic,
//! after the equations of the NOAA.
use super::{kit::*, when::{self, Wall, DAY, MIN}};
use std::f32::consts::{PI, TAU};
use vt_draw::{Canvas, Colour, Name, Role, R};
use vt_search::weather::Place;

// ---------- the sun ----------
/// Its upper edge touches the horizon, and the air lifts it a little: then its middle is so many degrees high.
const EDGE: f64 = -0.833;
/// From so many degrees below the horizon on it is getting light.
const DAWN: f64 = -6.;
fn sin(deg: f64) -> f64 { deg.to_radians().sin() }
fn cos(deg: f64) -> f64 { deg.to_radians().cos() }
/// At a moment: how far north of the equator it stands (degrees), and how many minutes a sundial is ahead of an even clock.
fn stand(ms: i64) -> (f64, f64) {
    let t = (ms as f64 / DAY as f64 + 2_440_587.5 - 2_451_545.) / 36_525.;
    let long = (280.466_46 + t * (36_000.769_83 + t * 0.000_303_2)).rem_euclid(360.);
    let way = 357.529_11 + t * (35_999.050_29 - 0.000_153_7 * t);
    let round = 0.016_708_634 - t * (0.000_042_037 + 0.000_000_126_7 * t);
    let centre = sin(way) * (1.914_602 - t * (0.004_817 + 0.000_014 * t)) + sin(2. * way) * (0.019_993 - 0.000_101 * t) + sin(3. * way) * 0.000_289;
    let node = 125.04 - 1934.136 * t;
    let seen = long + centre - 0.005_69 - 0.004_78 * sin(node);
    let tilt = 23.439_291 - t * 0.013_004_2 + 0.002_56 * cos(node);
    let y = (tilt / 2.).to_radians().tan().powi(2);
    let ahead = y * sin(2. * long) - 2. * round * sin(way) + 4. * round * y * sin(way) * cos(2. * long) - 0.5 * y * y * sin(4. * long) - 1.25 * round * round * sin(2. * way);
    ((sin(tilt) * sin(seen)).asin().to_degrees(), 4. * ahead.to_degrees())
}
/// How high it stands, and how far it is past its highest place of the day (-180 to 180), degrees.
fn height(p: (f64, f64), ms: i64) -> (f64, f64) {
    let (north, ahead) = stand(ms);
    let past = (ms.rem_euclid(DAY) as f64 / MIN as f64 + ahead + 4. * p.1) / 4. - 180.;
    let past = (past + 180.).rem_euclid(360.) - 180.;
    ((sin(p.0) * sin(north) + cos(p.0) * cos(north) * cos(past)).clamp(-1., 1.).asin().to_degrees(), past)
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Sun { /** Sunrise and sunset in unix ms, whole minutes; and how long the day is, exactly */ Between(i64, i64, i64), Always, Never }
impl Sun {
    fn long(&self) -> i64 { match self { Sun::Between(.., long) => *long, Sun::Always => DAY, Sun::Never => 0 } }
    /// How many minutes longer than another day.
    fn over(&self, o: Sun) -> i64 { (self.long() - o.long() + MIN / 2).div_euclid(MIN) }
}
/// The nearest full minute.
fn minute(ms: i64) -> i64 { (ms + MIN / 2).div_euclid(MIN) * MIN }
/// The day whose noon by the clocks there is `noon`.
fn sun_of((lat, lon): (f64, f64), noon: i64) -> Sun {
    // Its own noon: the one next to that of the clocks, also where the date line makes a bend.
    let mut top = noon.div_euclid(DAY) * DAY + DAY / 2 - (lon * 4. * MIN as f64) as i64;
    top += ((noon - top) as f64 / DAY as f64).round() as i64 * DAY;
    let half = |ms: i64| { let north = stand(ms).0; (sin(EDGE) - sin(lat) * sin(north)) / (cos(lat) * cos(north)) };
    let first = half(top);
    if first > 1. { return Sun::Never; }
    if first < -1. { return Sun::Always; }
    let find = |side: f64| {
        let mut at = top;
        for _ in 0..4 { at = top + ((side * half(at).clamp(-1., 1.).acos().to_degrees() * 4. - stand(at).1) * MIN as f64) as i64; }
        at
    };
    let (a, z) = (find(-1.), find(1.));
    Sun::Between(minute(a), minute(z), z - a)
}

// ---------- the sky ----------
/// By the height of the sun: the sky above and at the horizon, in the morning and in the evening. A little over it, it jumps by a step nobody sees: before that both
/// ends are dark enough for white words, after it light enough for dark ones.
const SKY: [(f32, [u32; 2], [u32; 2]); 10] = [
    (-18., [0x0f1329, 0x20274a], [0x0f1329, 0x20274a]),
    (-12., [0x171d40, 0x333768], [0x181b3e, 0x393463]),
    (-6., [0x2d3466, 0x6b5083], [0x302f61, 0x7a486c]),
    (-1.5, [0x474f88, 0x935a7a], [0x4b4980, 0x9f5263]),
    (1.2, [0x6a71a7, 0xa75f71], [0x756ea5, 0xb45a4f]),
    (1.2, [0x7379b1, 0xb06879], [0x7e76af, 0xbe6358]),
    (4.5, [0xa5b7de, 0xf3cdc0], [0xaeb1d8, 0xf6c6a4]),
    (11., [0xb4cfea, 0xf5e6d6], [0xb7cbe6, 0xf7e0c4]),
    (28., [0xaed0ec, 0xe6f0f3], [0xaed0ec, 0xe8f0ef]),
    (60., [0xa2caeb, 0xddedf5], [0xa2caeb, 0xddedf5]),
];
/// `past`: how far the sun is past its highest place, degrees. Morning and evening pass into each other around noon and midnight.
fn sky(high: f64, past: f64) -> (Colour, Colour) {
    let (high, late) = (high as f32, (1. + sin(past) as f32) / 2.);
    let i = SKY.iter().rposition(|k| k.0 <= high).unwrap_or(0);
    let (a, z) = (&SKY[i], &SKY[(i + 1).min(SKY.len() - 1)]);
    let k = if z.0 > a.0 { ((high - a.0) / (z.0 - a.0)).clamp(0., 1.) } else { 0. };
    let end = |j: usize| { let of = |s: &(f32, [u32; 2], [u32; 2])| Colour::hex(s.1[j]).mix(Colour::hex(s.2[j]), late); of(a).mix(of(z), k) };
    (end(0), end(1))
}
fn bright(c: Colour) -> f32 { let q = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }; 0.2126 * q(c.r) + 0.7152 * q(c.g) + 0.0722 * q(c.b) }
fn contrast(a: Colour, b: Colour) -> f32 { let (a, b) = (bright(a), bright(b)); (a.max(b) + 0.05) / (a.min(b) + 0.05) }
/// The two inks for a sky: white or dark blue, and the quiet one as quiet as it can be read on both ends.
fn inks((top, low): (Colour, Colour)) -> (Colour, Colour) {
    let (dark, own) = (Colour::hex(0x080d1c), Colour::hex(0x1b2c42));
    let worst = |k: Colour| contrast(k, top).min(contrast(k, low));
    let day = worst(dark) > worst(WHITE);
    // The first of these that is easy to read; near the horizon only the strongest is.
    let ink = if day { if worst(own) >= 7. { own } else { dark } } else { WHITE };
    let middle = top.mix(low, 0.5);
    let quiet = (0..8).rev().map(|n| ink.mix(middle, n as f32 * 0.05)).find(|k| worst(*k) >= 4.8).unwrap_or(ink);
    (ink, quiet)
}

// ---------- what is told ----------
/// Where the sun is drawn: on its way over the horizon or under it, 0 at the beginning, 1 at the end; or on a round that never meets it, 0 at midnight.
#[derive(Clone, Copy, Debug, PartialEq)]
enum At { Up(f32), Down(f32), High(f32), Deep(f32) }
#[derive(Clone, Debug, PartialEq)]
struct Told {
    at: At, sky: (Colour, Colour),
    /// How high the sun comes today, degrees.
    top: f32,
    rise: Option<Wall>, set: Option<Wall>, line: String, more: String,
    /// The next moment at which something else is told.
    next: i64,
}
/// "8 h 24 min"
fn span(min: i64) -> String { match (min / 60, min % 60) { (0, m) => format!("{m} min"), (h, 0) => format!("{h} h"), (h, m) => format!("{h} h {m} min") } }
/// "2 min longer", or nothing when both are the same.
fn change(min: i64) -> Option<String> { (min != 0).then(|| format!("{} {}", span(min.abs()), if min > 0 { "longer" } else { "shorter" })) }
impl Told {
    fn of(p: &Place, now: when::Now) -> Told {
        let at = (p.lat.clamp(-89.9, 89.9), p.lon);
        let wall = |ms: i64| when::time_in(&p.zone, ms).unwrap_or_else(|| when::local(ms));
        let t = wall(now.ms);
        let away = t.flat() - now.ms.div_euclid(1000) * 1000;
        let noon = |n: i64| (t.day() + n) * DAY + DAY / 2 - away;
        let sun = |n: i64| sun_of(at, noon(n));
        // Of the full minute: so nothing changes between two looks at the clock.
        let ((high, past), (north, _)) = (height(at, now.ms.div_euclid(MIN) * MIN), stand(noon(0)));
        // In summer far in the north the sun of today sets after midnight.
        let up = [0, -1, 1].into_iter().find(|n| matches!(sun(*n), Sun::Between(a, z, _) if (a..z).contains(&now.ms)));
        let day = up.unwrap_or(0);
        let part = |a: i64, z: i64| ((now.ms - a) as f32 / (z - a).max(1) as f32).clamp(0., 1.);
        let turn = (past as f32 + 180.) / 360.;
        let step = after(now.ms, 5 * MIN);
        let base = Told { at: At::High(turn), sky: sky(high, past), top: (90. - (at.0 - north).abs()) as f32, rise: None, set: None, line: String::new(), more: String::new(), next: step };
        let (a, z) = match sun(day) {
            Sun::Always => return Told { line: "The sun does not set today.".into(), ..base },
            Sun::Never => return Told { at: At::Deep(turn), line: "The sun does not rise today.".into(), ..base },
            Sun::Between(a, z, _) => (a, z),
        };
        let base = Told { rise: Some(wall(a)), set: Some(wall(z)), ..base };
        let light = |at: At, next: i64| Told {
            at, line: format!("{} of daylight", span((z - a) / MIN)),
            more: change(sun(day).over(sun(day - 1))).map_or("As long as yesterday".into(), |c| format!("{c} than yesterday")),
            next: if next > now.ms { step.min(next) } else { step }, ..base.clone()
        };
        if up.is_some() { return light(At::Up(part(a, z)), z); }
        let morning = now.ms < a;
        // The night: from the last sunset to the next sunrise.
        let (from, to) = if morning { (if let Sun::Between(_, z, _) = sun(-1) { z } else { a - DAY / 2 }, Some(a)) } else { (z, if let Sun::Between(a, ..) = sun(1) { Some(a) } else { None }) };
        let at = At::Down(part(from, to.unwrap_or(from + DAY / 2)));
        if morning && high > DAWN { return light(at, a); }
        let Some(to) = to else { return Told { at, line: if sun(1) == Sun::Never { "The sun does not rise tomorrow." } else { "The sun does not set tomorrow." }.into(), ..base } };
        let (coming, than) = if morning { ("Today", "yesterday") } else { ("Tomorrow", "today") };
        let n = if morning { 0 } else { 1 };
        Told {
            at, line: format!("Sunrise in {}", span((to - now.ms + MIN - 1).div_euclid(MIN))),
            more: change(sun(n).over(sun(n - 1))).map_or(format!("{coming} will be as long as {than}"), |c| format!("{coming} will be {c}")),
            next: after(now.ms, MIN), ..base
        }
    }
}
/// The next full step of the clock.
fn after(ms: i64, step: i64) -> i64 { (ms.div_euclid(step) + 1) * step }

// ---------- the card ----------
/// Where the way of the sun is drawn: its middle, half its width, the horizon, how far it may rise.
struct Way { x: f32, a: f32, low: f32, high: f32 }
const DEEP: f32 = 13.;
#[derive(Default)]
pub struct Daylight;
impl Daylight {
    fn told(x: &Ctx) -> Option<Told> { x.d.settings.weather_place.as_ref().map(|p| Told::of(p, x.now)) }
    fn way(x: &Ctx) -> Way { if x.size() == "m" { Way { x: 172., a: 140., low: 94., high: 66. } } else { Way { x: 82., a: 60., low: 88., high: 60. } } }
    fn own(l: &Look) -> bool { !l.mono && l.forced.is_none() }
    /// Before a place is chosen: a sky at no hour.
    fn calm(l: &Look) -> (Colour, Colour) { if l.dark { (Colour::hex(0x2a3246), Colour::hex(0x434d63)) } else { (Colour::hex(0xc3d2e0), Colour::hex(0xe9e8e4)) } }
    fn whole(x: &Ctx) -> R { let (w, h) = super::board::css(x.size()); R::new(0., 0., w, h) }
}
const ASK: &str = "Choose a place for the weather";
/// A piece of an ellipse from the angle `from` to `to` (0: right, a quarter: below), as a path.
fn bow(x: f32, y: f32, a: f32, b: f32, from: f32, to: f32) -> String {
    (0..=48).map(|i| { let k = from + (to - from) * i as f32 / 48.; format!("{}{:.2} {:.2}", if i == 0 { 'M' } else { 'L' }, x + a * k.cos(), y + b * k.sin()) }).collect()
}
/// The same as short dashes with even gaps; none near the place `not`.
#[allow(clippy::too_many_arguments)]
fn dashes(x: f32, y: f32, a: f32, b: f32, from: f32, to: f32, not: (f32, f32)) -> String {
    let at = |k: f32| (x + a * k.cos(), y + b * k.sin());
    let (mut out, mut gone, mut was) = (String::new(), 0., at(from));
    let mut start: Option<(f32, f32)> = None;
    for i in 1..=600 {
        let p = at(from + (to - from) * i as f32 / 600.);
        gone += (p.0 - was.0).hypot(p.1 - was.1);
        was = p;
        let on = gone % 6.5 < 2.2;
        if on && start.is_none() { start = Some(p); }
        if !on { if let Some(s) = start.take() { if (p.0 - not.0).hypot(p.1 - not.1) > 10. { out += &format!("M{:.2} {:.2}L{:.2} {:.2}", s.0, s.1, p.0, p.1); } } }
    }
    out
}
impl Card for Daylight {
    fn dress(&self, x: &Ctx, l: &mut Look) {
        if !Daylight::own(l) { return; }
        let sky = Daylight::told(x).map_or_else(|| Daylight::calm(l), |t| t.sky);
        let (ink, quiet) = inks(sky);
        (l.plate, l.ink, l.ink2, l.line, l.fill, l.dark) = (sky.0, ink, quiet, ink.a(0.12), ink.a(0.08), ink == WHITE);
    }
    fn ground(&self, x: &Ctx, l: &Look) -> Ground {
        if !Daylight::own(l) { return Ground::Plate(l.plate); }
        // `dress` has said by the ink whether it is dark; before a place is chosen that is the look of the PC.
        let (a, z) = Daylight::told(x).map_or_else(|| Daylight::calm(l), |t| t.sky);
        Ground::Down(a, z)
    }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) {
        let (wide, w, all) = (x.size() == "m", Daylight::way(x), Daylight::whole(x));
        let told = Daylight::told(x);
        let line = |c: &mut Canvas, path: &str, width: f32, k: f32| c.svg_line(path, all.w, all.h, all, width, l.ink.a(k));
        let high = w.high * told.as_ref().map_or(0.8, |t| 0.5 + 0.5 * (t.top / 65.).clamp(0., 1.));
        let hair = hair(c, 1.);
        c.fill(R::new(16., w.low, all.w - 32., hair), 0., l.ink.a(0.26));
        let Some(told) = told else {
            line(c, &bow(w.x, w.low, w.a, high, PI, TAU), 1.5, 0.4);
            line(c, &dashes(w.x, w.low, w.a, DEEP, 0., PI, (-99., 0.)), 1.2, 0.34);
            even(c, ASK, f(13., 600).line(17.), 16., if wide { 122. } else { 112. }, all.w - 32., l.ink, vt_draw::Align::Centre);
            if x.down(all) { c.fill(all, ROUND, l.ink.a(0.08)); }
            return;
        };
        // The way, and on it the sun.
        let (sx, sy) = match told.at {
            At::Up(k) => {
                let k = PI + PI * k;
                line(c, &dashes(w.x, w.low, w.a, DEEP, 0., PI, (-99., 0.)), 1.2, 0.34);
                line(c, &bow(w.x, w.low, w.a, high, PI, k), 1.75, if bright(l.ink) > 0.4 { 0.85 } else { 0.6 });
                line(c, &bow(w.x, w.low, w.a, high, k, TAU), 1.5, 0.3);
                (w.x + w.a * k.cos(), w.low + high * k.sin())
            }
            At::Down(k) => {
                let p = (w.x + w.a * (PI * k).cos(), w.low + DEEP * (PI * k).sin());
                line(c, &bow(w.x, w.low, w.a, high, PI, TAU), 1.5, 0.3);
                line(c, &dashes(w.x, w.low, w.a, DEEP, 0., PI, p), 1.2, 0.5);
                p
            }
            At::High(k) => {
                let (b, a) = (high * 0.36, w.a * 0.94);
                let y = w.low - 12. - b;
                line(c, &bow(w.x, y, a, b, 0., TAU), 1.5, 0.45);
                (w.x - a * (TAU * k).sin(), y + b * (TAU * k).cos())
            }
            At::Deep(k) => {
                let (b, y) = (7., w.low + 13.);
                let p = (w.x - w.a * (TAU * k).sin(), y + b * (TAU * k).cos());
                line(c, &dashes(w.x, y, w.a, b, 0., TAU, p), 1.2, 0.5);
                p
            }
        };
        if matches!(told.at, At::Up(_) | At::High(_)) {
            let (core, air) = (l.g(Colour::hex(if l.dark { 0xffe3b8 } else { 0xffcf6b })), l.g(Colour::hex(if l.dark { 0xffb27a } else { 0xffe39a })));
            for (r, k) in [(22., 0.55), (12., 0.75)] { c.glow(R::new(sx - r, sy - r, 2. * r, 2. * r), r, sx, sy, r, r, &[(0., air.a(k)), (0.3, air.a(k * 0.7)), (1., air.a(0.))]); }
            c.circle(sx, sy, 6.5, core);
            let light = l.g(Colour::hex(0xfff6dc));
            c.glow(R::new(sx - 6., sy - 6., 12., 12.), 6., sx, sy, 6., 6., &[(0., light), (0.35, light.a(0.9)), (1., light.a(0.))]);
        } else {
            // Under the horizon only a pale disc is left of it.
            c.circle(sx, sy, 8., l.ink.a(0.13));
            c.circle(sx, sy, 4.5, if Daylight::own(l) { l.ink.mix(told.sky.1, 0.22) } else { l.ink });
        }
        // The words.
        let times = [&told.rise, &told.set].map(|t| t.as_ref().map(|t| when::figures(t.h, t.min, x.d.settings.clock24)));
        let y = if wide { 113. } else { 109. };
        for (i, time) in times.iter().enumerate() {
            let Some((figures, half)) = time else { continue };
            let (bold, small) = (f(if wide { 13. } else { 12. }, 600).tabular(), f(11., 500));
            let (a, b) = (c.measure(figures, &bold), if half.is_empty() { 0. } else { c.measure(half, &small) + 2.5 });
            let left = if i == 0 { 16. } else { all.w - 16. - a - b };
            t(c, figures, bold, left, y, a + 1., 16., l.ink);
            if b > 0. { t(c, half, small, left + a + 2.5, y + 0.5, b + 1., 16., l.ink2); }
        }
        if wide {
            let alone = told.more.is_empty();
            mid(c, &told.line, f(13., 500), 78., if alone { 122. } else { y }, 188., 16., l.ink);
            mid(c, &told.more, f(11., 500), 60., y + 19., 224., 15., l.ink2);
        } else if told.rise.is_some() {
            let small = f(11., 500);
            // The longest of these lines is a hair wider than the card has room for.
            let small = if c.measure(&told.line, &small) > 132. { small.em(-0.02) } else { small };
            mid(c, &told.line, small, 14., 130., 136., 15., l.ink2);
        } else {
            even(c, &told.line, f(12., 500).line(16.), 16., 116., 132., l.ink, vt_draw::Align::Centre);
        }
        if x.down(all) { c.fill(all, ROUND, l.ink.a(0.08)); }
    }
    fn key(&self, x: &Ctx) -> u64 {
        let p = x.d.settings.weather_place.as_ref().map(|p| (p.lat.to_bits(), p.lon.to_bits(), &p.zone));
        hash(&(p, Daylight::told(x).map(|t| (t.line, t.more, t.rise, t.set)), x.now.ms.div_euclid(5 * MIN), x.d.settings.clock24, x.down(Daylight::whole(x))))
    }
    /// The sun moves by a hair in five minutes; what is left until sunrise is counted in minutes.
    fn next(&self, x: &Ctx) -> Option<i64> { Daylight::told(x).map(|t| t.next) }
    fn spots(&self, x: &Ctx) -> Vec<Spot> { vec![Spot { r: Daylight::whole(x), act: Act::Panel("weather", "The weather could not open.") }] }
    fn names(&self, x: &Ctx) -> Vec<Name> {
        let text = match (Daylight::told(x), &x.d.settings.weather_place) {
            (Some(t), Some(p)) => {
                let clock = |w: &Wall| when::clock(w, x.d.settings.clock24);
                let times = t.rise.as_ref().zip(t.set.as_ref()).map_or(String::new(), |(a, z)| format!("sunrise {}, sunset {}. ", clock(a), clock(z)));
                format!("Daylight in {}: {times}{}{}", p.name, t.line, if t.more.is_empty() { String::new() } else { format!(". {}", t.more) })
            }
            _ => ASK.into(),
        };
        vec![say("daylight", Role::Button, Daylight::whole(x), text)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::when::Now;
    fn place(lat: f64, lon: f64, zone: &str) -> Place { Place { name: "There".into(), region: String::new(), lat, lon, zone: zone.into() } }
    fn there(p: &Place, y: i32, m: u32, d: u32, h: u32, min: u32) -> Now {
        let flat = Wall { y, m, d, h, min, s: 0 }.flat();
        Now::at(flat - when::away(&p.zone, flat).unwrap())
    }
    fn near(w: Option<Wall>, h: u32, min: u32) { let w = w.unwrap(); let off = (w.h * 60 + w.min) as i32 - (h * 60 + min) as i32; println!("{:02}:{:02} for {h:02}:{min:02}", w.h, w.min); assert!(off.abs() <= 3, "{w:?}"); }
    #[test]
    fn the_sun_of_three_cities() {
        let lisbon = place(38.72, -9.14, "Europe/Lisbon");
        let t = Told::of(&lisbon, there(&lisbon, 2026, 12, 28, 12, 0));
        near(t.rise, 7, 54); near(t.set, 17, 23);
        let sydney = place(-33.87, 151.21, "Australia/Sydney");
        let t = Told::of(&sydney, there(&sydney, 2026, 12, 28, 12, 0));
        near(t.rise, 5, 45); near(t.set, 20, 8);
        let tromso = place(69.65, 18.96, "Europe/Oslo");
        let (dark, light) = (Told::of(&tromso, there(&tromso, 2026, 12, 28, 12, 0)), Told::of(&tromso, there(&tromso, 2026, 6, 21, 23, 0)));
        assert!(matches!(dark.at, At::Deep(_)) && dark.line == "The sun does not rise today.");
        assert!(matches!(light.at, At::High(_)) && light.line == "The sun does not set today.");
    }
    #[test]
    fn what_it_says_from_midnight_to_midnight() {
        let p = place(38.72, -9.14, "Europe/Lisbon");
        let at = |h, min| Told::of(&p, there(&p, 2026, 12, 28, h, min));
        assert_eq!(at(2, 44).line, "Sunrise in 5 h 10 min");
        assert!(at(7, 40).line.ends_with("of daylight") && matches!(at(7, 40).at, At::Down(k) if k > 0.95));
        assert!(matches!(at(12, 38).at, At::Up(k) if (k - 0.5).abs() < 0.02));
        // A week after the shortest day it grows by 20 seconds, in the middle of January by more than a minute, in October it loses two and a half.
        let on = |m, d, h| Told::of(&p, there(&p, 2026, m, d, h, 0)).more;
        assert_eq!((on(12, 28, 12), on(12, 28, 22)), ("As long as yesterday".into(), "Tomorrow will be as long as today".into()));
        assert_eq!((on(1, 15, 12), on(1, 15, 22), on(1, 15, 3)), ("1 min longer than yesterday".into(), "Tomorrow will be 1 min longer".into(), "Today will be 1 min longer".into()));
        assert!(on(10, 15, 12).ends_with("min shorter than yesterday"));
        assert!(at(22, 0).line.starts_with("Sunrise in 9 h"));
        // Nothing that is told changes before the card is asked to look again.
        let mut now = there(&p, 2026, 12, 28, 0, 0);
        let end = now.ms + DAY;
        while now.ms < end {
            let t = Told::of(&p, now);
            assert!(t.next > now.ms && t.next - now.ms <= 5 * MIN);
            let late = Told::of(&p, Now::at(t.next - 1));
            assert_eq!((&t.line, &t.more, t.rise), (&late.line, &late.more, late.rise), "{:?}", now.t);
            now = Now::at(t.next);
        }
    }
    /// The sun of a summer day far in the north sets after midnight; and at the date line noon is at noon.
    #[test]
    fn odd_places() {
        let p = place(64.15, -21.94, "Atlantic/Reykjavik");
        let t = Told::of(&p, there(&p, 2026, 6, 21, 0, 1));
        assert!(matches!(t.at, At::Up(k) if k > 0.99), "{t:?}");
        let p = place(1.87, -157.4, "Pacific/Kiritimati");
        let t = Told::of(&p, there(&p, 2026, 6, 21, 12, 30));
        assert!(matches!(t.at, At::Up(k) if (k - 0.5).abs() < 0.05), "{t:?}");
        for lat in [-90., 90., 0.] { Told::of(&place(lat, 180., "No/Where"), Now::at(0)); }
    }
    #[test]
    fn every_word_can_be_read_at_every_hour() {
        let mut worst = (99f32, 0i64);
        for (lat, lon, zone) in [(38.72, -9.14, "Europe/Lisbon"), (69.65, 18.96, "Europe/Oslo"), (-33.87, 151.21, "Australia/Sydney"), (0., 0., "UTC")] {
            let p = place(lat, lon, zone);
            for (m, d) in [(12, 28), (3, 20), (6, 21)] { for n in 0..144 {
                let now = Now::at(there(&p, 2026, m, d, 0, 0).ms + n * 10 * MIN);
                let (a, z) = Told::of(&p, now).sky;
                let (ink, quiet) = inks((a, z));
                for g in [a, a.mix(z, 0.25), a.mix(z, 0.5), a.mix(z, 0.75), z] { for k in [ink, quiet] { let v = contrast(k, g); if v < worst.0 { worst = (v, now.ms); } } }
            } }
        }
        // And every height for itself, so that no moment slips through.
        for i in -900..900 { for past in [-90., 0., 90.] { let s = sky(i as f64 / 10., past); let (ink, quiet) = inks(s); for g in [s.0, s.0.mix(s.1, 0.5), s.1] { for k in [ink, quiet] { let v = contrast(k, g); if v < worst.0 { worst = (v, i); } } } } }
        for dark in [false, true] { let s = Daylight::calm(&Look::new(Wish { dark, ..Default::default() }, 0., None)); let (ink, _) = inks(s); worst.0 = worst.0.min(contrast(ink, s.0)).min(contrast(ink, s.1)); }
        println!("least contrast {:.2} at {}", worst.0, worst.1);
        assert!(worst.0 >= 4.5, "{worst:?}");
    }
}
