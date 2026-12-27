//! Today, large and quiet, like a page of a calendar on the wall.
use super::{kit::*, when::{self, Wall}};
use vt_draw::{Align, Canvas, Colour, Cut, Font, Name, Role, R};

#[derive(Default)]
pub struct Date;
/// The seven days (as numbers of days) of the week that begins on `first` and holds `day`.
fn week(day: i64, first: usize) -> [i64; 7] { let a = day - (when::weekday(day) as i64 - first as i64).rem_euclid(7); std::array::from_fn(|i| a + i as i64) }
/// "Monday, 28 December 2026"
fn long(t: &Wall) -> String { format!("{}, {} {} {}", t.name(), t.d, t.month(), t.y) }
fn serif(size: f32) -> Font { Font::new(size, 400).cut(Cut::Serif).em(0.) }
fn whole(x: &Ctx) -> R { let (w, h) = super::board::css(x.size()); R::new(0., 0., w, h) }
impl Card for Date {
    fn dress(&self, x: &Ctx, l: &mut Look) { super::soft::dress(x, l, "paper"); }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) {
        let t = &x.now.t;
        if x.down(whole(x)) { c.fill(whole(x), ROUND, l.fill); }
        // The page: the weekday, the day, and in the small card the month.
        let m = x.size() == "m";
        let (wide, top) = if m { (150., 10.) } else { (164., 0.) };
        mid(c, t.name(), f(13., 600), 8., 17. + top, wide - 16., 18., l.red);
        c.text(&t.d.to_string(), &serif(if m { 98. } else { 92. }).em(-0.02), R::new(8., 28. + top, wide - 16., if m { 106. } else { 100. }), l.ink, Align::Centre);
        if !m { c.text(t.month(), &serif(16.), R::new(8., 126., wide - 16., 22.), l.ink2, Align::Centre); return; }
        // The week that it stands in.
        let year = end(c, &t.y.to_string(), f(12., 500), 164., 42., 160., 20., l.ink2);
        c.text(t.month(), &serif(21.), R::new(164., 35., 154. - year, 30.), l.ink, Align::Left);
        let one = hair(c, 1.);
        c.fill(R::new(164., 71., 160., one), 0., l.line);
        let on = match l.forced { Some(s) => (s.light, s.on_light), None if l.mono => (WHITE, Colour::hex(0x1c1c1e)), None => (l.red, l.plate) };
        for (i, d) in week(t.day(), x.d.week.0).into_iter().enumerate() {
            let (name, free, bx) = (when::DAYS[when::weekday(d)], x.d.week.1[when::weekday(d)], 160. + i as f32 * 24.);
            let now = d == t.day();
            mid(c, &name[..1], f(11., 600), bx, 81., 24., 14., if now { l.red } else { l.ink2 });
            if now { c.circle(bx + 12., 112., 11.5, on.0); }
            mid(c, &when::date(d).2.to_string(), f(13., if now { 700 } else { 500 }).em(0.).tabular(), bx, 103., 24., 18., if now { on.1 } else if free { l.ink2 } else { l.ink });
        }
    }
    fn key(&self, x: &Ctx) -> u64 { hash(&(x.now.t.day(), x.d.week, x.size(), x.down(whole(x)), x.word("colour"))) }
    fn next(&self, x: &Ctx) -> Option<i64> { Some(when::midnight(&x.now.t, 1)) }
    fn spots(&self, x: &Ctx) -> Vec<Spot> { vec![Spot { r: whole(x), act: Act::Panel("today", "The calendar could not open.") }] }
    fn names(&self, x: &Ctx) -> Vec<Name> { vec![say("open", Role::Button, whole(x), long(&x.now.t))] }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(y: i32, m: u32, d: u32, first: usize) -> [u32; 7] { week(when::number(y, m, d), first).map(|n| when::date(n).2) }
    #[test]
    fn the_week_begins_where_it_does_here() {
        // 28 December 2026 is a Monday: over the end of the year.
        assert_eq!(row(2026, 12, 28, 0), [27, 28, 29, 30, 31, 1, 2]);
        assert_eq!(row(2026, 12, 28, 1), [28, 29, 30, 31, 1, 2, 3]);
        assert_eq!(row(2026, 12, 28, 6), [26, 27, 28, 29, 30, 31, 1]);
        assert_eq!(week(when::number(2026, 12, 28), 1).map(when::date)[4], (2027, 1, 1));
        // Wednesday, 30 September, and Tuesday, 29 February: over the end of a month.
        assert_eq!((row(2026, 9, 30, 0), row(2028, 2, 29, 1)), ([27, 28, 29, 30, 1, 2, 3], [28, 29, 1, 2, 3, 4, 5]));
        for first in 0..7 { for day in 20_000..20_030 { let w = week(day, first); assert!(w.contains(&day) && when::weekday(w[0]) == first); } }
    }
    #[test]
    fn the_whole_date() { assert_eq!(long(&Wall { y: 2026, m: 9, d: 30, ..Default::default() }), "Wednesday, 30 September 2026"); }
}
