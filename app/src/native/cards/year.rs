//! The year as dots, one for every day.
use super::{kit::*, when::{self, Wall}};
use vt_draw::{Align, Canvas, Cut, Font, Name, Role, R};

/// How dense the days are that are gone, and those to come. In December nearly all of them are gone: full ink would be a wall.
const GONE: f32 = 0.66;
const COMES: f32 = 0.24;
#[derive(Default)]
pub struct Year;
/// Which day of the year it is, from 1, and how many the year has.
fn count(t: &Wall) -> (i64, i64) { let first = when::number(t.y, 1, 1); (t.day() - first + 1, when::number(t.y + 1, 1, 1) - first) }
fn days(n: i64) -> String { format!("{n} day{}", if n == 1 { "" } else { "s" }) }
/// The words at the right, by the option `count`.
fn tail(how: &str, day: i64, all: i64) -> String {
    match how {
        "gone" => format!("{} gone", days(day)),
        // Rounded down: 100% only on the last day.
        "percent" => format!("{}%", 100 * day.clamp(0, all) / all.max(1)),
        _ if day >= all => "Last day".into(),
        _ => format!("{} left", days(all - day)),
    }
}
/// How far apart the days are, and how large a dot is in parts of that.
const DOT: f32 = 0.3;
/// The middle of every dot, in the order of the days, and how far apart they are. The outer dots touch the edges of the words above them.
fn places(size: &str, t: &Wall) -> (Vec<(f32, f32)>, f32) {
    let all = count(t).1;
    let step = |cols: i64, wide: f32| wide / ((cols - 1) as f32 + 2. * DOT);
    let grid = |y: f32, cols: i64, step: f32| (0..all).map(|i| (16. + ((i % cols) as f32 + DOT) * step, y + ((i / cols) as f32 + DOT) * step)).collect();
    match size {
        "m" => { let s = step(34, 312.); (grid(48., 34, s), s) }
        // A line for every month, after its letter.
        "l" => { let s = step(31, 290.); ((1..=12).flat_map(|m| (0..length(t.y, m)).map(move |d| (38. + (d as f32 + DOT) * s, line(m)))).collect(), s) }
        _ => { let s = step(22, 132.); (grid(47., 22, s), s) }
    }
}
/// The middle of the line of a month in the large card.
fn line(m: u32) -> f32 { 78. + (m - 1) as f32 * 22.2 }
fn length(y: i32, m: u32) -> i64 { (if m == 12 { when::number(y + 1, 1, 1) } else { when::number(y, m + 1, 1) }) - when::number(y, m, 1) }
impl Card for Year {
    fn dress(&self, x: &Ctx, l: &mut Look) { super::soft::dress(x, l, "sage"); }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) {
        let (t, (day, all)) = (&x.now.t, count(&x.now.t));
        let (w, _) = super::board::css(x.size());
        let (big, small, y, h) = match x.size() { "m" => (22., 12., 15., 24.), "l" => (30., 13., 15., 34.), _ => (19., 11., 15., 22.) };
        let used = c.text(&t.y.to_string(), &Font::new(big, 400).cut(Cut::Serif).em(0.), R::new(16., y, w - 32., h), l.ink, Align::Left);
        end(c, &tail(x.word("count"), day, all), f(small, 500), 16. + used + 6., y + 1., w - 38. - used, h, l.ink2);
        let (at, step) = places(x.size(), t);
        for (i, (px, py)) in (1..).zip(&at) {
            if i == day { c.circle(*px, *py, step * 0.74, l.red.a(0.28)); c.circle(*px, *py, step * 0.45, l.red); } else { c.circle(*px, *py, step * DOT, if i < day { l.ink.a(GONE) } else { l.ink.a(COMES) }); }
        }
        if x.size() == "l" { for (m, name) in (1..).zip(when::MONTHS) { self::t(c, &name[..1], f(11., 600), 16., line(m) - 7., 20., 14., l.ink2); } }
    }
    fn key(&self, x: &Ctx) -> u64 { hash(&(x.now.t.day(), x.size(), x.word("count"), x.word("colour"))) }
    fn next(&self, x: &Ctx) -> Option<i64> { Some(when::midnight(&x.now.t, 1)) }
    fn names(&self, x: &Ctx) -> Vec<Name> {
        let ((w, h), t, (day, all)) = (super::board::css(x.size()), &x.now.t, count(&x.now.t));
        let left = if day >= all { "the last day".into() } else { format!("{} left", days(all - day)) };
        vec![say("year", Role::Image, R::new(0., 0., w, h), format!("{}: day {day} of {all}, {left}", t.y))]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vt_draw::Colour;
    fn wall(y: i32, m: u32, d: u32) -> Wall { Wall { y, m, d, ..Default::default() } }
    fn words(y: i32, m: u32, d: u32) -> [String; 3] { let (day, all) = count(&wall(y, m, d)); ["left", "gone", "percent"].map(|h| tail(h, day, all)) }
    #[test]
    fn days_that_are_gone_and_left() {
        assert_eq!(words(2026, 12, 28), ["3 days left", "362 days gone", "99%"]);
        assert_eq!(words(2026, 1, 1), ["364 days left", "1 day gone", "0%"]);
        assert_eq!(words(2026, 12, 30), ["1 day left", "364 days gone", "99%"]);
        assert_eq!(words(2026, 12, 31), ["Last day", "365 days gone", "100%"]);
        assert_eq!(words(2028, 2, 29), ["306 days left", "60 days gone", "16%"]);
        assert_eq!(words(2028, 12, 31), ["Last day", "366 days gone", "100%"]);
        assert_eq!(tail("", 1, 365), tail("left", 1, 365));
        for y in [2026, 2028] {
            let all = count(&wall(y, 1, 1)).1;
            for d in 1..=all { let p: i64 = tail("percent", d, all).trim_end_matches('%').parse().unwrap(); assert!((0..=100).contains(&p) && (p == 100) == (d == all), "{y} {d}: {p}"); }
        }
    }
    #[test]
    fn a_dot_for_every_day_and_none_outside() {
        for (y, n) in [(2026, 365), (2028, 366), (2100, 365)] { for size in ["s", "m", "l"] {
            let ((at, step), (w, h)) = (places(size, &wall(y, 1, 1)), super::super::board::css(size));
            assert_eq!(at.len(), n, "{y} {size}");
            assert!(at.iter().all(|(x, y)| x - step * DOT > 15.9 && x + step * DOT < w - 15.9 && y + step * DOT < h - 14.), "{y} {size}");
        } }
    }
    #[test]
    fn the_days_to_come_can_be_seen() {
        let light = |c: Colour| { let q = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }; 0.2126 * q(c.r) + 0.7152 * q(c.g) + 0.0722 * q(c.b) };
        let mut all: Vec<(Colour, Colour)> = super::super::soft::ALL.iter().map(|s| (Colour::hex(s.plate), Colour::hex(s.ink))).collect();
        for dark in [false, true] { let l = Look::new(Wish { dark, ..Default::default() }, 0., None); all.push((l.plate, l.ink)); }
        for (plate, ink) in all { let (a, b) = (light(plate), light(plate.mix(ink, COMES))); let far = (a.max(b) + 0.05) / (a.min(b) + 0.05); assert!(far >= 1.5, "{plate:?}: {far:.2}"); }
    }
}
