//! Clock, World Clock and Calendar, after ui/widgets/faces/clock.js, calendar.js and time.css.
use super::{kit::*, when::{self, Wall, MIN}};
use serde_json::Value;
use vt_draw::{Canvas, Colour, Name, Role, R};

const UNKNOWN: &str = "–";
const AMBER: Colour = Colour::hex(0xff9500);

// ---------- a dial ----------
struct Dial { face: Colour, mark: Colour, edge: Colour, bold: Colour, second: Colour }
/// `at`: a part of the round (0 to 1, from the top) and how far from the middle.
fn at(cx: f32, cy: f32, part: f32, r: f32) -> (f32, f32) { let a = part * std::f32::consts::TAU; (cx + r * a.sin(), cy - r * a.cos()) }
#[allow(clippy::too_many_arguments)]
fn ticks(c: &mut Canvas, (cx, cy): (f32, f32), n: u32, from: f32, long: f32, skip: u32, width: f32, k: Colour) {
    for i in (0..n).filter(|i| skip == 0 || i % skip != 0) {
        let p = i as f32 / n as f32;
        let (a, z) = (at(cx, cy, p, from), at(cx, cy, p, from - long));
        c.line(a.0, a.1, z.0, z.1, width, k);
    }
}
/// The twelve marks of the plain dial, as one drawing: on clear glass the pieces of a mark must not lie on each other.
fn marks() -> &'static str {
    static M: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    M.get_or_init(|| (0..12).map(|i| { let p = i as f32 / 12.; let (a, z) = (at(82., 82., p, 63.), at(82., 82., p, 50.7)); format!("M{:.2} {:.2}L{:.2} {:.2}", a.0, a.1, z.0, z.1) }).collect())
}
/// A hand of the page is a box of its own that is turned: its edges lie on whole pixels before that, the point it is turned around does not.
struct Hand { x0: f32, x1: f32, y0: f32, y1: f32, o: (f32, f32), turn: (f32, f32), k: f32 }
impl Hand {
    /// `long` from the middle to the tip, `back` beyond the middle.
    fn new(c: &Canvas, (cx, cy): (f32, f32), part: f32, wide: f32, long: f32, back: f32) -> Hand {
        let (k, near) = (c.scale(), |v: f32| (v + 0.5).floor());
        let (left, top) = ((cx - wide / 2.) * k, (cy - long) * k);
        let (l, t) = (near(left), near(top));
        Hand { x0: l + near(left - l), x1: l + near(left - l + wide * k), y0: t + near(top - t), y1: t + near(top - t + (long + back) * k), o: (l + wide * k / 2., t + long * k), turn: (part * std::f32::consts::TAU).sin_cos(), k }
    }
    fn at(&self, x: f32, y: f32) -> (f32, f32) { let (x, y, (s, z)) = (x - self.o.0, y - self.o.1, self.turn); ((self.o.0 + x * z - y * s) / self.k, (self.o.1 + x * s + y * z) / self.k) }
    /// A piece of it from y0 to y1 (pixels), `wide` pixels; with round ends or flat ones.
    #[allow(clippy::too_many_arguments)]
    fn piece(&self, c: &mut Canvas, x: f32, y0: f32, y1: f32, wide: f32, round: bool, k: Colour) {
        let half = if round { wide / 2. } else { 0. };
        let (a, z) = (self.at(x, y0 + half), self.at(x, y1 - half));
        c.line(a.0, a.1, z.0, z.1, wide / self.k, k);
        if round { c.circle(a.0, a.1, half / self.k, k); c.circle(z.0, z.1, half / self.k, k); }
    }
    fn whole(&self, c: &mut Canvas, k: Colour) { self.piece(c, (self.x0 + self.x1) / 2., self.y0, self.y1, self.x1 - self.x0, true, k); }
}
/// Where the hands of a wall clock stand, in parts of the round: hour, minute.
fn hands(t: &Wall) -> (f32, f32) { ((t.h % 12) as f32 / 12. + t.min as f32 / 720., t.min as f32 / 60.) }

// ---------- one clock ----------
pub struct Clock;
impl Clock {
    fn city<'a>(x: &'a Ctx) -> Option<(&'a str, &'a str)> { let c = x.opt("city"); c["name"].as_str().filter(|n| !n.is_empty()).map(|n| (n, c["zone"].as_str().unwrap_or_default())) }
    fn time(x: &Ctx) -> Option<Wall> { match Clock::city(x) { Some((_, zone)) => when::time_in(zone, x.now.ms), None => Some(x.now.t) } }
    fn digital(x: &Ctx) -> bool { x.word("style") == "digital" }
}
/// "Saturday, December 26"
pub fn long_day(t: &Wall) -> String { format!("{}, {} {}", t.name(), t.month(), t.d) }
impl Card for Clock {
    fn names(&self, x: &Ctx) -> Vec<Name> {
        let (city, here, h24) = (Clock::city(x).map(|c| c.0), x.now.t, x.d.settings.clock24);
        let time = Clock::time(x).map_or("the time is not known".into(), |t| {
            let day = if city.is_some() && t.day() != here.day() { format!("{}, ", day_word(&t, &here).to_lowercase()) } else { String::new() };
            format!("{}, {day}{}", when::clock(&t, h24), long_day(&t))
        });
        vec![say("clock", Role::Image, R::new(12., 12., 140., 140.), format!("{}{time}", city.map_or(String::new(), |c| format!("{c}: "))))]
    }
    /// A clock lies on a dark plate in both appearances, as on the Mac.
    fn dress(&self, _: &Ctx, l: &mut Look) {
        if l.mono { l.ink2 = l.ink; } else { (l.plate, l.ink, l.ink2, l.line) = (Colour::hex(0x1c1c1e), WHITE, WHITE.a(0.72), WHITE.a(0.14)); }
    }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) {
        let (city, t) = (Clock::city(x), Clock::time(x));
        if Clock::digital(x) {
            let (time, half) = t.map_or((UNKNOWN.into(), ""), |t| when::figures(t.h, t.min, x.d.settings.clock24));
            let (small, plain) = (f(11., 600), f(11., 500));
            let used = end(c, half, small, 16., 16., 132., 15., l.ink);
            let day = t.map_or("Time not known", |t| t.name());
            let (over, font) = city.map_or((day, small), |(n, _)| (n, f(11., 700)));
            self::t(c, over, font, 16., 16., 126. - used, 15., l.ink);
            self::t(c, &time, thin(44.).em(-0.02).tabular(), 13., 50.5, 138., 48., l.ink);
            if city.is_some() { self::t(c, day, plain, 16., 118., 132., 15., l.ink2); }
            if let Some(t) = t { self::t(c, &format!("{} {}", t.month(), t.d), plain, 16., 133., 132., 15., l.ink2); }
            return;
        }
        let d = match l.forced {
            Some(s) => Dial { face: s.canvas, mark: s.text, edge: s.text, bold: Colour::hex(0x8f8f93), second: s.light },
            None if l.mono => Dial { face: WHITE.a(0.16), mark: WHITE, edge: WHITE.a(0.3), bold: WHITE.a(0.5), second: l.ink },
            None => Dial { face: WHITE, mark: Colour::hex(0x1d1d1f), edge: BLACK.a(0.16), bold: Colour::hex(0x8f8f93), second: AMBER },
        };
        let m = (82., 82.);
        c.circle(m.0, m.1, 69.5, d.face);
        c.ring(m.0, m.1, 70., 1., 0., 1., d.edge);
        if x.word("style") == "numerals" {
            ticks(c, m, 60, 66.5, 3., 5, 1., d.mark.a(d.mark.a * 0.4));
            ticks(c, m, 12, 66.5, 5., 0, 1.5, d.mark);
            for n in 1..=12 { let (px, py) = at(m.0, m.1, n as f32 / 12., 52.); numeral(c, n, 15., px, py, d.mark); }
        } else {
            c.svg_line(marks(), 164., 164., R::new(0., 0., 164., 164.), 4.7, d.bold);
        }
        if let Some((n, _)) = city { mid(c, &if t.is_some() { n.to_owned() } else { format!("{n} {UNKNOWN}") }, f(10., 600), 46., 46., 72., 16., d.mark); }
        let Some(t) = t else { return };
        let (h, min) = hands(&t);
        for (part, long) in [(h, 39.), (min, 64.)] {
            // Thin at the pin, full from there on.
            let hand = Hand::new(c, m, part, 5.5, long, 0.);
            let (middle, k) = ((hand.x0 + hand.x1) / 2., hand.k);
            hand.piece(c, middle, hand.y1 - 14. * k, hand.y1, 2. * k, false, d.mark);
            hand.piece(c, middle, hand.y0, hand.y1 - 12. * k, hand.x1 - hand.x0, true, d.mark);
        }
        if !l.calm { Hand::new(c, m, x.now.t.s as f32 / 60., 1.5, 65., 11.).whole(c, d.second); }
        rimmed(c, R::new(77.5, 77.5, 9., 9.), 2.5, d.mark, l.g(AMBER));
    }
    fn key(&self, x: &Ctx) -> u64 {
        let second = if Clock::digital(x) || x.d.calm { 60 } else { x.now.t.s };
        hash(&(Clock::time(x).map(|t| (t.day(), t.h, t.min)), second, x.d.settings.clock24))
    }
    fn next(&self, x: &Ctx) -> Option<i64> { Some(if Clock::digital(x) || x.d.calm { after(x.now.ms, MIN) } else { after(x.now.ms, 1000) }) }
}
/// The next full second or minute.
pub fn after(ms: i64, step: i64) -> i64 { (ms.div_euclid(step) + 1) * step }
/// A figure on the dial: its middle at x, and it stands .36 of its size below y.
fn numeral(c: &mut Canvas, n: u32, size: f32, x: f32, y: f32, k: Colour) {
    let font = if size > 12. { f(size, 600).em(-0.02) } else { f(size, 600) };
    let (s, h) = (n.to_string(), size * 1.2);
    let w = c.measure(&s, &font);
    c.crisp(false);
    c.text(&s, &font, R::new(x - w / 2., y + size * 0.36 - stands(size, h, c.scale()), w + 1., h), k, vt_draw::Align::Left);
    c.crisp(true);
}
/// How far below the top of a line box of this height the letters stand, css px.
fn stands(size: f32, h: f32, scale: f32) -> f32 {
    let (px, h) = (size * scale, h * scale);
    let (up, down) = ((px * 0.96875).round(), (px * 0.241_210_9).round());
    (up + ((h - up - down) / 2.).floor()) / scale
}

// ---------- four cities ----------
pub struct World;
/// Cities whose zone goes by an old name or by a city that fewer people look for.
fn city_of(zone: &str) -> String {
    if zone.is_empty() || ["Etc", "UTC", "GMT"].iter().any(|p| zone.strip_prefix(p).is_some_and(|r| !r.starts_with(|c: char| c.is_alphanumeric() || c == '_'))) { return "Local Time".into(); }
    let n = zone.rsplit('/').next().unwrap_or(zone).replace('_', " ");
    match n.as_str() { "Calcutta" | "Kolkata" => "Mumbai", "Saigon" => "Ho Chi Minh City", "Katmandu" => "Kathmandu", "Rangoon" => "Yangon", "Kiev" => "Kyiv", "Godthab" => "Nuuk", "Faeroe" => "Faroe", _ => return n }.into()
}
/// "−5:30 HRS"
fn apart(min: i64) -> String { let a = min.abs(); if min == 0 { "0 HRS".into() } else { format!("{}{}{} HRS", if min < 0 { '−' } else { '+' }, a / 60, if a % 60 > 0 { format!(":{:02}", a % 60) } else { String::new() }) } }
/// Seen from here. More than a day apart the day has its name.
pub fn day_word(t: &Wall, here: &Wall) -> &'static str { match t.day() - here.day() { -1 => "Yesterday", 0 => "Today", 1 => "Tomorrow", _ => t.name() } }
struct City { name: String, t: Option<Wall> }
impl World {
    fn cities(x: &Ctx) -> Vec<City> {
        let of = |v: &Value| {
            let here = v["here"].as_bool() == Some(true);
            let name = if here { city_of(&when::home()) } else { v["name"].as_str().unwrap_or_default().to_owned() };
            (!name.is_empty()).then(|| City { name, t: if here { Some(x.now.t) } else { when::time_in(v["zone"].as_str().unwrap_or_default(), x.now.ms) } })
        };
        let chosen: Vec<City> = x.opt("cities").as_array().map(|l| l.iter().filter_map(of).take(4).collect()).unwrap_or_default();
        if !chosen.is_empty() { return chosen; }
        let city = |n: &str, z: &str| City { name: n.into(), t: when::time_in(z, x.now.ms) };
        vec![City { name: city_of(&when::home()), t: Some(x.now.t) }, city("London", "Europe/London"), city("New York", "America/New_York"), city("Tokyo", "Asia/Tokyo")]
    }
}
/// "5 hours 30 minutes behind"
fn far(min: i64) -> String {
    if min == 0 { return "same time as here".into(); }
    let (h, m) = (min.abs() / 60, min.abs() % 60);
    let all: Vec<String> = (h > 0).then(|| format!("{h} hour{}", if h == 1 { "" } else { "s" })).into_iter().chain((m > 0).then(|| format!("{m} minutes"))).collect();
    format!("{} {}", all.join(" "), if min < 0 { "behind" } else { "ahead" })
}
impl Card for World {
    fn names(&self, x: &Ctx) -> Vec<Name> {
        let (all, here) = (World::cities(x), x.now.t);
        let side = (316. - 78. * all.len() as f32) / all.len() as f32 / 2.;
        all.into_iter().enumerate().map(|(i, c)| {
            let words = c.t.map_or("the time is not known".into(), |t| format!("{}, {}, {}, {}", when::clock(&t, x.d.settings.clock24), day_word(&t, &here).to_lowercase(), if (6..18).contains(&t.h) { "day" } else { "night" }, far((t.flat() - here.flat()).div_euclid(MIN))));
            say(("city", i, &c.name), Role::Image, R::new(14. + side + i as f32 * (78. + 2. * side), 25.5, 78., 113.), format!("{}: {words}", c.name))
        }).collect()
    }
    fn dress(&self, _: &Ctx, l: &mut Look) { if l.mono { l.ink2 = l.ink; } }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) {
        let all = World::cities(x);
        let side = (316. - 78. * all.len() as f32) / all.len() as f32 / 2.;
        for (i, v) in all.iter().enumerate() {
            let left = 14. + side + i as f32 * (78. + 2. * side);
            let night = v.t.is_some_and(|t| !(6..18).contains(&t.h));
            let (face, mark, edge) = match l.forced {
                Some(s) => (s.canvas, s.text, s.text),
                None if night => (l.g(Colour::hex(0x26262a)), WHITE, WHITE.a(0.3)),
                None => (WHITE, l.g(Colour::hex(0x1d1d1f)), BLACK.a(0.16)),
            };
            let box_ = c.snap(R::new(left + 9., 25.5, 60., 60.));
            let m = (box_.x + 30., box_.y + 30.);
            c.circle(m.0, m.1, 29.5, face);
            c.ring(m.0, m.1, 30., 1., 0., 1., edge);
            ticks(c, m, 12, 26.5, 2.5, 0, 1.2, mark.a(mark.a * 0.7));
            for n in [12, 3, 6, 9] { let (px, py) = at(m.0, m.1, n as f32 / 12., 19.5); numeral(c, n, 10., px, py, mark); }
            if let Some(t) = v.t {
                let (h, min) = hands(&t);
                let real = (left + 39., 55.5);
                Hand::new(c, real, h, 2.5, 14., 0.).whole(c, mark);
                Hand::new(c, real, min, 2., 23., 0.).whole(c, mark);
                rimmed(c, R::new(left + 36., 52.5, 6., 6.), 1.5, mark, face);
            }
            mid(c, &v.name, f(11., 600), left + 1., 93.5, 76., 15., l.ink);
            let tab = f(11., 500).tabular();
            mid(c, v.t.map_or(UNKNOWN, |t| day_word(&t, &x.now.t)), tab, left, 108.5, 78., 15., l.ink2);
            if let Some(t) = v.t { mid(c, &apart((t.flat() - x.now.t.flat()).div_euclid(MIN)), tab, left, 123.5, 78., 15., l.ink2); }
        }
    }
    fn key(&self, x: &Ctx) -> u64 { hash(&World::cities(x).iter().map(|c| (c.name.clone(), c.t.map(|t| (t.day(), t.h, t.min)))).collect::<Vec<_>>()) }
    fn next(&self, x: &Ctx) -> Option<i64> { Some(after(x.now.ms, MIN)) }
}

// ---------- calendar ----------
/// `turned`: months away from this one, only in the large card and until the day is another one.
#[derive(Default)]
pub struct Calendar { turned: i32, day: i64 }
/// Which days of a month stand where: cells of the first week before the first one, and the last day.
fn month(y: i32, m: u32, first: usize) -> (i64, i64, i64) {
    let a = when::number(y, m, 1);
    let next = if m == 12 { when::number(y + 1, 1, 1) } else { when::number(y, m + 1, 1) };
    (a, (when::weekday(a) as i64 - first as i64).rem_euclid(7), next - a)
}
impl Calendar {
    fn shown(&self, t: &Wall) -> (i32, u32) { let n = t.y * 12 + t.m as i32 - 1 + self.turned; (n.div_euclid(12), n.rem_euclid(12) as u32 + 1) }
    /// The grid in a box: `names` high the line with the days of the week, each week `week` high, `cell` the room of a day.
    #[allow(clippy::too_many_arguments)]
    fn grid(&self, c: &mut Canvas, x: &Ctx, l: &Look, r: R, names: f32, cell: f32, size: f32, large: bool) {
        let ((y, m), (first, free)) = (self.shown(&x.now.t), x.d.week);
        let (_, lead, last) = month(y, m, first);
        let weeks = (lead + last + 6) / 7;
        let high = ((r.h - names) / weeks as f32).min(if large { 1000. } else { 19. });
        let col = r.w / 7.;
        let of = |i: usize| free[(first + i) % 7];
        for i in 0..7 {
            let (name, left) = (when::DAYS[(first + i) % 7], r.x + i as f32 * col);
            let k = if large || of(i) { l.ink2 } else { l.ink };
            let font = f(if large { 11. } else { size }, if of(i) { 500 } else { 600 });
            let font = if large { font } else { font.tabular() };
            if large { mid(c, &name[..3], font, left, r.y, col, names, k); } else { mid(c, &name[..1], font, left + (col - cell) / 2., r.y + (names - cell) / 2., cell, cell, k); }
        }
        for w in 0..weeks {
            let mut top = r.y + names + w as f32 * high;
            let mut room = high;
            if large { let one = hair(c, 1.); c.fill(R::new(r.x, top, r.w, one), 0., l.line); top += one; room -= one; }
            for i in 0..7usize {
                let n = w * 7 + i as i64 - lead + 1;
                if !(1..=last).contains(&n) { continue; }
                let b = R::new(r.x + i as f32 * col + (col - cell) / 2., top + (room - cell) / 2., cell, cell);
                let now = (y, m, n as u32) == (x.now.t.y, x.now.t.m, x.now.t.d);
                let (mut k, mut heavy) = if of(i) { (l.ink2, 500) } else { (l.ink, if large { 500 } else { 600 }) };
                if now {
                    let (disc, on) = match l.forced { Some(s) => (s.light, s.on_light), None if l.mono => (WHITE, Colour::hex(0x1c1c1e)), None => (l.red_fill, WHITE) };
                    c.fill(b, cell / 2., disc);
                    (k, heavy) = (on, 700);
                }
                let font = f(size, heavy);
                mid(c, &n.to_string(), if large { font } else { font.tabular() }, b.x, b.y, cell, cell, k);
            }
        }
    }
    const BACK: R = R::new(268., 16., 28., 28.);
    const NEXT: R = R::new(300., 16., 28., 28.);
    /// "Today", before the arrows.
    const HOME: R = R::new(203.5, 16., 60.5, 28.);
}
impl Card for Calendar {
    fn names(&self, x: &Ctx) -> Vec<Name> {
        let ((w, h), t, (y, m)) = (super::board::css(x.size()), &x.now.t, self.shown(&x.now.t));
        let mut out = vec![say("open", Role::Button, R::new(0., 0., w, h), format!("Today is {}, {}. Open Today", long_day(t), t.y))];
        if x.size() != "l" { return out; }
        let month = format!("{} {y}", when::MONTHS[m as usize - 1]);
        out.push(say("month", Role::Text, R::new(20., 16., 180., 28.), &month));
        if self.turned != 0 { out.push(say("home", Role::Button, Calendar::HOME, "Today")); }
        out.extend([say("back", Role::Button, Calendar::BACK, "Previous Month"), say("next", Role::Button, Calendar::NEXT, "Next Month")]);
        out.push(say("grid", Role::Image, R::new(16., 48., 312., 280.), format!("{month} begins on a {}", when::DAYS[when::weekday(when::number(y, m, 1))])));
        out
    }
    fn dress(&self, _: &Ctx, l: &mut Look) { if l.mono { l.ink2 = l.ink; } }
    fn hear(&mut self, x: &Ctx) { if self.day != x.now.t.day() { (self.day, self.turned) = (x.now.t.day(), 0); } }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) {
        let (w, h) = super::board::css(x.size());
        let (t, (y, m)) = (&x.now.t, self.shown(&x.now.t));
        let buttons = [Calendar::BACK, Calendar::NEXT, Calendar::HOME];
        let on_button = x.size() == "l" && buttons.iter().take(if self.turned != 0 { 3 } else { 2 }).any(|b| x.down(*b));
        if x.down(R::new(0., 0., w, h)) && !on_button { c.fill(R::new(0., 0., w, h), ROUND, l.fill); }
        let head = f(11., 600);
        match x.size() {
            "s" => { self::t(c, &t.month().to_uppercase(), head, 18., 16., 128., 16., l.red); self.grid(c, x, l, R::new(13., 33.5, 138., 121.5), 19., 18., 10., false); }
            "m" => {
                self::t(c, &t.name().to_uppercase(), head, 18., 16., 150., 16., l.red);
                self::t(c, &t.d.to_string(), thin(44.).em(-0.02), 16., 32., 152., 46., l.ink);
                self::t(c, &format!("{} {y}", when::MONTHS[m as usize - 1]), f(13., 600), 18., 133., 150., 16., l.ink2);
                self.grid(c, x, l, R::new(180., 16., 148., 133.), 19., 18., 11., false);
            }
            _ => {
                let name = when::MONTHS[m as usize - 1];
                // The space between both belongs to the heavy words.
                let wide = self::t(c, &format!("{name} "), f(17., 700), 20., 16., 180., 28., l.ink);
                self::t(c, &y.to_string(), f(17., 500), 20. + wide, 16., 80., 28., l.ink2);
                for (b, sign) in [(Calendar::BACK, "left"), (Calendar::NEXT, "right")] {
                    if x.hot(b) { c.fill(b, 14., l.fill); }
                    c.save();
                    if x.down(b) { c.opacity(0.7); }
                    c.symbol(sign, 14., b.x + 14., b.y + 13., l.ink);
                    c.restore();
                }
                if self.turned != 0 {
                    let b = Calendar::HOME;
                    if l.mono { c.stroke(b, 14., 1., if x.hot(b) { l.ink } else { l.line }); } else { c.fill(b, 14., l.fill); }
                    mid(c, "Today", button(12., 600), b.x, b.y, b.w, b.h, l.ink);
                }
                self.grid(c, x, l, R::new(16., 48., 312., 280.), 24., 28., 14., true);
            }
        }
    }
    fn key(&self, x: &Ctx) -> u64 { hash(&(x.now.t.day(), self.turned, x.d.week)) }
    /// Until midnight nothing changes.
    fn next(&self, x: &Ctx) -> Option<i64> { Some(when::midnight(&x.now.t, 1)) }
    fn spots(&self, x: &Ctx) -> Vec<Spot> {
        let (w, h) = super::board::css(x.size());
        let mut all = vec![Spot { r: R::new(0., 0., w, h), act: Act::Panel("today", "The calendar could not open.") }];
        if x.size() == "l" {
            all.push(Spot { r: Calendar::BACK, act: Act::Month(-1) });
            all.push(Spot { r: Calendar::NEXT, act: Act::Month(1) });
            if self.turned != 0 { all.push(Spot { r: Calendar::HOME, act: Act::Month(0) }); }
        }
        all
    }
    fn took(&mut self, a: &Act, _: &Ctx) { if let Act::Month(n) = a { self.turned = if *n == 0 { 0 } else { (self.turned + n).clamp(-12_000, 12_000) }; } }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_month_begins_on_its_day() {
        // December 2026 begins on a Tuesday.
        assert_eq!(month(2026, 12, 0), (when::number(2026, 12, 1), 2, 31));
        assert_eq!(month(2026, 12, 1).1, 1);
        assert_eq!((month(2026, 2, 0).1, month(2026, 2, 0).2, month(2028, 2, 0).2), (0, 28, 29));
        let c = Calendar { turned: -13, day: 0 };
        assert_eq!(c.shown(&Wall { y: 2026, m: 1, d: 5, ..Default::default() }), (2024, 12));
    }
    #[test]
    fn cities_and_how_far_they_are() {
        assert_eq!((city_of("Asia/Calcutta"), city_of("America/New_York"), city_of("Etc/GMT+5"), city_of("America/Argentina/Buenos_Aires")), ("Mumbai".into(), "New York".into(), "Local Time".into(), "Buenos Aires".into()));
        assert_eq!((apart(0), apart(-330), apart(210), apart(60)), ("0 HRS".into(), "−5:30 HRS".into(), "+3:30 HRS".into(), "+1 HRS".into()));
    }
}
