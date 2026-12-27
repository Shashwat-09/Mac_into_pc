//! The glasses of water drunk today: one glass that fills. A click is a glass more, the small button takes one back; every day begins with an empty one.
use super::{kit::*, soft, when};
use serde_json::{json, Value};
use vt_draw::{Canvas, Colour, Cut, Name, Role, R};

const MOST: u32 = 30;
/// How long the water rises, ms, and how long a click is believed after its answer when the card does not say the same.
const RISE: i64 = 350;
const TRUST: i64 = 4000;
const CARD: R = R::new(0., 0., 164., 164.);
const LESS: R = R::new(15., 122., 26., 26.);

/// The day of a count, and the count.
type Kept = (i64, u32);
#[derive(Default)]
pub struct Water {
    /// Clicks that have no answer yet, in their order: what each of them wants to keep.
    asked: Vec<Kept>,
    /// What shows until the card itself says it.
    wish: Option<Kept>, trust: i64,
    /// The water moves: from how full, and since when.
    rise: Option<(f32, i64)>,
}
fn number(v: &Value) -> Option<i64> { v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)).or_else(|| v.as_str()?.trim().parse().ok()) }
fn goal(x: &Ctx) -> u32 { number(x.opt("goal")).filter(|n| (1..=i64::from(MOST)).contains(n)).map_or(8, |n| n as u32) }
fn read(v: &Value) -> Option<Kept> { Some((number(&v["day"])?, number(&v["count"])?.clamp(0, i64::from(MOST)) as u32)) }
fn part(n: u32, goal: u32) -> f32 { (n as f32 / goal.max(1) as f32).min(1.) }
impl Water {
    fn count(&self, x: &Ctx) -> u32 { let today = x.now.t.day(); self.wish.or_else(|| read(&x.item.opt)).filter(|k| k.0 == today).map_or(0, |k| k.1) }
    fn moving(&self, x: &Ctx) -> bool { !x.d.calm && self.rise.is_some_and(|r| (0..RISE).contains(&(x.now.ms - r.1))) }
    /// How full the glass is now, 0 to 1.
    fn full(&self, x: &Ctx) -> f32 {
        let to = part(self.count(x), goal(x));
        let Some((from, since)) = self.rise.filter(|_| self.moving(x)) else { return to };
        let left = 1. - (x.now.ms - since) as f32 / RISE as f32;
        to + (from - to) * left * left * left
    }
    /// Another count: the water goes there from where it stands.
    fn turn(&mut self, wish: Option<Kept>, x: &Ctx) { let from = self.full(x); self.wish = wish; self.rise = (part(self.count(x), goal(x)) != from).then_some((from, x.now.ms)); }
}

// ---------- the glass ----------
const MID: f32 = 112.;
const TOP: f32 = 25.;
const FOOT: f32 = 141.;
/// Half as wide as the glass is at this height, and how thick it is.
fn half(y: f32) -> f32 { 33. - 8.5 * (y - TOP) / (FOOT - TOP) }
const WALL: f32 = 4.;
/// How flat a round looks from here.
const FLAT: f32 = 0.135;
/// The outline from one end of a round down to the foot and up to the other end.
fn cup(y: f32, wall: f32, foot: f32) -> String {
    let (a, low) = (half(y) - wall, foot - 8.);
    let (b, d) = (half(low) - wall, half(foot) - wall);
    format!("M{:.2} {y:.2}L{:.2} {low:.2}Q{:.2} {:.2} {:.2} {:.2}Q{MID} {:.2} {:.2} {:.2}Q{:.2} {:.2} {:.2} {low:.2}L{:.2} {y:.2}",
        MID - a, MID - b, MID - d, foot - 0.4, MID - d + 8., foot + 0.7, foot + 2.7, MID + d - 8., foot + 0.7, MID + d, foot - 0.4, MID + b, MID + a)
}
fn round(y: f32, a: f32) -> String { let (l, r, b) = (MID - a, MID + a, a * FLAT); format!("M{l:.2} {y:.2}A{a:.2} {b:.2} 0 0 1 {r:.2} {y:.2}A{a:.2} {b:.2} 0 0 1 {l:.2} {y:.2}Z") }
fn glass(c: &mut Canvas, full: f32, l: &Look) {
    let own = l.g(if l.dark { Colour::hex(0x8db7e6) } else { Colour::hex(0x4f8fc7) });
    let ink = |a: f32| l.ink.a(a);
    let bare = l.mono || l.forced.is_some();
    if full > 0.002 {
        // Steps of a quarter pixel are fine enough, and few enough to be kept.
        let y = ((124. - full * 82.) * 4.).round() / 4.;
        let a = half(y) - WALL;
        c.save();
        // The very first drops fade in: there is no body yet to rise.
        c.opacity((full * 14.).min(1.));
        let body = format!("{}A{a:.2} {:.2} 0 0 1 {:.2} {y:.2}Z", cup(y, WALL, FOOT - 7.), a * FLAT, MID - a);
        let k = if bare { [0.34, 0.5, 0.2, 0.75] } else if l.dark { [0.42, 0.74, 0.3, 0.9] } else { [0.4, 0.78, 0.24, 0.62] };
        let tone = if bare { l.ink } else { own };
        c.svg_gradient(&body, 164., 164., CARD, (MID, y), (MID, FOOT - 6.), &[(0., tone.a(k[0])), (1., tone.a(k[1]))]);
        c.svg(&round(y, a), 164., 164., CARD, tone.a(k[2]));
        c.svg_line(&round(y, a), 164., 164., CARD, 0.9, tone.a(k[3]));
        c.restore();
    }
    // One light from the left, along the wall, that fades on its way down.
    let (from, to, x) = (TOP + 13., FOOT - 24., |y: f32| MID - half(y) + 8.5);
    let beam = format!("M{:.2} {from}Q{:.2} {:.2} {:.2} {from}L{:.2} {to}L{:.2} {to}Z", x(from), x(from) + 2.6, from - 3., x(from) + 5.2, x(to) + 2.6, x(to) + 1.4);
    let light = WHITE.a(if l.dark || bare { 0.34 } else { 0.72 });
    c.svg_gradient(&beam, 164., 164., CARD, (MID, from), (MID, to), &[(0., light), (0.35, light.a(light.a * 0.7)), (1., light.a(0.))]);
    c.svg_line(&cup(TOP, 0., FOOT), 164., 164., CARD, 1.3, ink(0.52));
    c.svg_line(&round(TOP, half(TOP)), 164., 164., CARD, 1.3, ink(0.52));
}

impl Card for Water {
    fn dress(&self, x: &Ctx, l: &mut Look) { soft::dress(x, l, "sky"); }
    fn names(&self, x: &Ctx) -> Vec<Name> {
        let (n, goal) = (self.count(x), goal(x));
        let mut out = vec![words(R::new(16., 12., 62., 48.), format!("{n} of {goal} glasses today"))];
        if n >= goal { out.push(words(R::new(16., 60., 66., 36.), "Done for today")); }
        out.push(say("add", Role::Button, CARD, "Add a glass"));
        if n > 0 { out.push(say("less", Role::Button, LESS, "Take one back")); }
        out
    }
    fn hear(&mut self, x: &Ctx) {
        // The card says it now, or it had the time to.
        if self.asked.is_empty() && self.wish.is_some_and(|w| read(&x.item.opt) == Some(w) || x.now.ms > self.trust || w.0 != x.now.t.day()) { self.wish = None; }
        if !self.moving(x) { self.rise = None; }
    }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) {
        let (n, goal) = (self.count(x), goal(x));
        glass(c, self.full(x), l);
        t(c, &n.to_string(), f(50., 400).em(-0.02).cut(Cut::Serif), 15., 9., 66., 54., l.ink);
        if n < goal { t(c, &format!("of {goal}"), f(15., 400).em(0.).cut(Cut::Italic), 17., 59., 60., 20., l.ink2); }
        if n >= goal { c.lines("Done for\ntoday", &f(15., 400).em(0.).cut(Cut::Italic).line(17.), R::new(17., 61., 66., 36.), l.red, vt_draw::Align::Left, 2); }
        if n > 0 {
            disc(c, LESS, if x.down(LESS) { l.ink.a(0.2) } else if x.hot(LESS) { l.ink.a(0.14) } else { l.fill });
            let (mx, my) = LESS.mid();
            c.line(mx - 4.5, my, mx + 4.5, my, 1.4, l.ink2);
        }
    }
    fn key(&self, x: &Ctx) -> u64 { hash(&(self.count(x), goal(x), x.hot(LESS), x.down(LESS), self.moving(x).then_some(x.now.ms))) }
    fn next(&self, x: &Ctx) -> Option<i64> { Some(if self.moving(x) { x.now.ms + 1 } else { when::midnight(&x.now.t, 1) }) }
    fn spots(&self, x: &Ctx) -> Vec<Spot> {
        let (n, day) = (self.count(x), x.now.t.day());
        let keep = |n: u32| Act::Keep(json!({ "day": day, "count": n }));
        let mut out = vec![Spot { r: CARD, act: keep((n + 1).min(MOST)) }];
        if n > 0 { out.push(Spot { r: LESS, act: keep(n - 1) }); }
        out
    }
    /// It shows at once, so that the next click counts from here.
    fn took(&mut self, a: &Act, x: &Ctx) {
        let Act::Keep(v) = a else { return };
        let Some(k) = read(v) else { return };
        self.asked.push(k);
        self.turn(Some(k), x);
    }
    fn done(&mut self, a: &Act, ok: bool, x: &Ctx) {
        let Act::Keep(v) = a else { return };
        let Some(i) = read(v).and_then(|k| self.asked.iter().position(|o| *o == k)) else { return };
        self.asked.remove(i);
        self.trust = x.now.ms + TRUST;
        // Only the last one pressed decides: back to the one before it, or to what is kept.
        if !ok && i == self.asked.len() { self.turn(self.asked.last().copied(), x); }
    }
}

#[cfg(test)]
mod tests {
    use super::{*, when::{Now, Wall, DAY}};
    use crate::widgets::Item;
    const MORNING: Wall = Wall { y: 2026, m: 12, d: 28, h: 10, min: 9, s: 30 };
    fn today() -> i64 { MORNING.day() }
    fn card(opt: Value) -> Item { Item { id: "w".into(), kind: "water".into(), size: "s".into(), opt, ..Default::default() } }
    fn at<'a>(item: &'a Item, d: &'a Data, ms: i64) -> Ctx<'a> { Ctx { item, d, now: Now::at(when::moment(&MORNING) + ms), mouse: None, press: None, scale: 1. } }
    fn shown(opt: Value) -> u32 { Water::default().count(&at(&card(opt), &Data::default(), 0)) }
    /// A click on this place: what it does, and that the card took it.
    fn click(w: &mut Water, x: &Ctx, (px, py): (f32, f32)) -> Act { let a = w.spots(x).into_iter().rev().find(|s| s.r.has(px, py)).unwrap().act; w.took(&a, x); a }
    const ADD: (f32, f32) = (82., 82.);
    const BACK: (f32, f32) = (28., 136.);

    #[test]
    fn every_day_begins_with_an_empty_glass() {
        assert_eq!((shown(json!({ "day": today(), "count": 3 })), shown(json!({ "day": today() - 1, "count": 3 })), shown(json!({ "day": today() + 1, "count": 3 })), shown(Value::Null)), (3, 0, 0, 0));
        assert_eq!((shown(json!({ "day": today(), "count": 900 })), shown(json!({ "day": today(), "count": -4 })), shown(json!({ "day": today(), "count": "x" }))), (30, 0, 0));
        let (i, d) = (card(json!({ "day": today(), "count": 5 })), Data::default());
        let n = Water::default().next(&at(&i, &d, 0)).unwrap();
        assert_eq!(n, when::midnight(&MORNING, 1));
        assert_eq!(Water::default().count(&at(&i, &d, DAY)), 0, "tomorrow");
    }
    #[test]
    fn the_goal_is_a_number_or_a_word_for_it() {
        for (v, n) in [(json!(6), 6), (json!("10"), 10), (json!(12.0), 12), (Value::Null, 8), (json!("many"), 8), (json!(0), 8), (json!(-3), 8), (json!(5000), 8), (json!([1]), 8)] {
            assert_eq!(goal(&at(&card(json!({ "goal": v })), &Data::default(), 0)), n, "{v}");
        }
    }
    #[test]
    fn a_click_adds_one_and_the_button_takes_it_back() {
        let (d, mut w) = (Data::default(), Water::default());
        let i = card(Value::Null);
        assert_eq!(w.spots(&at(&i, &d, 0)).len(), 1, "nothing to take back");
        assert_eq!(click(&mut w, &at(&i, &d, 0), ADD), Act::Keep(json!({ "day": today(), "count": 1 })));
        assert_eq!(click(&mut w, &at(&i, &d, 9), ADD), Act::Keep(json!({ "day": today(), "count": 2 })), "the first one has no answer yet");
        assert_eq!(w.count(&at(&i, &d, 10)), 2);
        assert_eq!(click(&mut w, &at(&i, &d, 20), BACK), Act::Keep(json!({ "day": today(), "count": 1 })));
        click(&mut w, &at(&i, &d, 30), BACK);
        click(&mut w, &at(&i, &d, 40), BACK);
        assert_eq!(w.count(&at(&i, &d, 50)), 1, "the button was gone at none: this one was a glass");
        let full = card(json!({ "day": today(), "count": 30 }));
        let mut w = Water::default();
        assert_eq!(click(&mut w, &at(&full, &d, 0), ADD), Act::Keep(json!({ "day": today(), "count": 30 })));
        assert_eq!(w.count(&at(&full, &d, 1)), 30);
    }
    #[test]
    fn what_failed_goes_back() {
        let (d, i) = (Data::default(), card(json!({ "day": today(), "count": 3 })));
        let mut w = Water::default();
        let a = click(&mut w, &at(&i, &d, 0), ADD);
        w.done(&a, false, &at(&i, &d, 60));
        assert_eq!(w.count(&at(&i, &d, 60)), 3);
        // Two: the second fails, the first may still come true. Then the other way round.
        let (a, b) = (click(&mut w, &at(&i, &d, 100), ADD), click(&mut w, &at(&i, &d, 110), ADD));
        w.done(&b, false, &at(&i, &d, 120));
        assert_eq!(w.count(&at(&i, &d, 120)), 4);
        w.done(&a, false, &at(&i, &d, 130));
        assert_eq!(w.count(&at(&i, &d, 130)), 3);
        let (a, b) = (click(&mut w, &at(&i, &d, 200), ADD), click(&mut w, &at(&i, &d, 210), ADD));
        w.done(&a, false, &at(&i, &d, 220));
        w.done(&b, true, &at(&i, &d, 230));
        w.hear(&at(&i, &d, 240));
        assert_eq!(w.count(&at(&i, &d, 240)), 5, "the last one holds both");
        // The card says it: from now on it is the one that counts.
        let i = card(json!({ "day": today(), "count": 5 }));
        w.hear(&at(&i, &d, 300));
        assert!(w.wish.is_none() && w.count(&at(&i, &d, 300)) == 5);
        let i = card(json!({ "day": today(), "count": 1 }));
        assert_eq!(w.count(&at(&i, &d, 400)), 1, "changed elsewhere");
    }
    #[test]
    fn the_water_rises_and_then_rests() {
        let (d, i) = (Data::default(), card(Value::Null));
        let mut w = Water::default();
        click(&mut w, &at(&i, &d, 0), ADD);
        let full = |w: &Water, ms| w.full(&at(&i, &d, ms));
        assert!(full(&w, 0) == 0. && full(&w, 100) > 0. && full(&w, 200) > full(&w, 100) && full(&w, 350) == 0.125);
        let x = at(&i, &d, 100);
        assert_eq!(w.next(&x), Some(x.now.ms + 1));
        assert_eq!(w.next(&at(&i, &d, 350)), Some(when::midnight(&MORNING, 1)));
        // A second click begins where the water stands.
        let was = full(&w, 100);
        click(&mut w, &x, ADD);
        assert!((full(&w, 100) - was).abs() < 1e-6);
        let calm = Data { calm: true, ..Default::default() };
        let mut w = Water::default();
        click(&mut w, &at(&i, &calm, 0), ADD);
        assert!(w.full(&at(&i, &calm, 1)) == 0.125 && w.next(&at(&i, &calm, 1)) == Some(when::midnight(&MORNING, 1)));
    }
    #[test]
    fn each_button_has_its_name_and_the_middle_adds() {
        let (d, i) = (Data::default(), card(json!({ "day": today(), "count": 9 })));
        let (w, x) = (Water::default(), at(&i, &d, 0));
        assert_eq!(w.names(&x).iter().map(|n| n.text.as_str()).collect::<Vec<_>>(), ["9 of 8 glasses today", "Done for today", "Add a glass", "Take one back"]);
        const { assert!(LESS.w >= 26. && LESS.h >= 26.) };
        let hit = |(px, py): (f32, f32)| w.spots(&x).iter().rposition(|s| s.r.has(px, py));
        assert_eq!((hit(CARD.mid()), hit(LESS.mid())), (Some(0), Some(1)));
    }
}
