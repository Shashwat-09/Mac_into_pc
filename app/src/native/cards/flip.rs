//! A clock whose figures stand on two leaves. When the minute is full the upper half of a leaf falls and uncovers the next one, for less than half a second.
use super::{kit::*, when::{self, Wall, MIN}};
use std::cell::RefCell;
use vt_draw::{Align, Canvas, Colour, Cut, Font, Image, Name, Role, R};

/// So long does a leaf fall, ms.
const FALL: i64 = 450;
/// The room between the halves of a leaf.
const GAP: f32 = 1.4;

/// What stands on a leaf: the figures, and "AM" or "PM" in its corner.
type Said = (String, &'static str);
/// Hours and minutes.
fn said(t: &Wall, h24: bool) -> [Said; 2] {
    let (s, half) = when::figures(t.h, t.min, h24);
    let (h, m) = s.split_once(':').unwrap_or((&s, ""));
    [(h.to_owned(), half), (m.to_owned(), "")]
}
/// Where the two leaves lie, how round they are and how large their figures.
struct Plan { leaves: [R; 2], round: f32, size: f32, mark: f32 }
fn plan(size: &str) -> Plan {
    match size {
        "m" => Plan { leaves: [R::new(16., 16., 151., 108.), R::new(177., 16., 151., 108.)], round: 14., size: 100., mark: 11. },
        // One over the other: side by side the figures would be a sixth smaller and the card half empty.
        _ => Plan { leaves: [R::new(16., 16., 132., 62.), R::new(16., 86., 132., 62.)], round: 11., size: 60., mark: 11. },
    }
}
/// The words of one leaf, whose box is `r`. The middle of the figures lies on the middle of the leaf, so that the gap cuts them in halves.
fn write(c: &mut Canvas, p: &Plan, r: R, (figures, half): &Said, k: Colour, mark: f32) {
    let font = Font::new(p.size, 600).cut(Cut::Board).em(0.);
    let high = p.size * 1.2;
    c.text(figures, &font, R::new(r.x, r.y + (r.h - high) / 2. + p.size * LOW, r.w, high), k, Align::Centre);
    if !half.is_empty() { c.text(half, &Font::new(p.mark, 600).cut(Cut::Board).em(0.02), R::new(r.x + 9., r.bottom() - 21., r.w / 2., 14.), k.a(k.a * mark), Align::Left); }
}
/// So far above the middle of its line stands the middle of a figure, in parts of its size.
const LOW: f32 = 0.0625;

/// How far a leaf has turned (0 to 180 degrees) after this part of its time: slowly at first, then it lands and springs back by a hair.
fn turned(t: f32) -> f32 {
    const LANDS: f32 = 0.82;
    if t < LANDS { let u = t / LANDS; 180. * u * u * (2.2 - 1.2 * u) } else { 180. - 11. * ((t - LANDS) / (1. - LANDS) * std::f32::consts::PI).sin().max(0.) }
}

/// A leaf that falls: since when, and for each of the two its old and its new words as pictures, because letters cannot be pressed flat.
struct Fall { since: i64, size: String, scale: f32, pics: RefCell<[Option<[Image; 2]>; 2]> }
/// `seen`: the time that stands on the leaves. It is the one of the last `hear`, so that no drawing in between shows the new minute before the leaf falls.
#[derive(Default)]
pub struct Flip { seen: Option<Wall>, fall: Option<Fall> }
impl Flip {
    fn time(&self, x: &Ctx) -> Wall { self.seen.unwrap_or(x.now.t) }
    /// How long it has been falling, ms.
    fn since(&self, x: &Ctx) -> Option<i64> {
        let f = self.fall.as_ref()?;
        Some(x.now.ms - f.since).filter(|n| (0..FALL).contains(n) && !x.d.calm && f.size == x.size() && f.scale == x.scale)
    }
}

/// The colours of a leaf.
struct Skin { up: [Colour; 2], down: [Colour; 2], ink: Colour, shade: Colour, light: Colour, pin: Colour, bed: Colour, edge: Option<Colour>, mark: f32 }
fn skin(l: &Look) -> Skin {
    if l.forced.is_some() { return Skin { up: [l.plate; 2], down: [l.plate; 2], ink: l.ink, shade: Colour::CLEAR, light: Colour::CLEAR, pin: l.ink, bed: l.plate, edge: Some(l.ink), mark: 1. }; }
    // Smoked, not white: over a bright picture the small letters would not be read on a lighter leaf.
    if l.mono { return Skin { up: [BLACK.a(0.2), BLACK.a(0.26)], down: [BLACK.a(0.24), BLACK.a(0.3)], ink: WHITE, shade: BLACK.a(0.3), light: WHITE.a(0.22), pin: WHITE.a(0.6), bed: Colour::CLEAR, edge: None, mark: 1. }; }
    // By day the leaves are as dark as the ink and the figures as light as the plate.
    let (leaf, ink) = if l.dark { (l.plate.mix(WHITE, 0.085), l.ink) } else { (l.ink.mix(l.plate, 0.05), l.plate) };
    let lit = |k: f32| leaf.mix(WHITE, k);
    Skin { up: [lit(0.05), lit(0.)], down: [lit(0.035), lit(0.015)], ink, shade: BLACK.a(0.35), light: WHITE.a(0.1), pin: lit(0.3), bed: leaf.mix(BLACK, 0.5), edge: None, mark: 0.8 }
}

/// One half of a leaf, pressed to `k` of its height towards the middle line; of it only what lies between y0 and y1 is seen.
struct Half<'a> { upper: bool, k: f32, wider: f32, seen: (f32, f32), said: &'a Said, pic: Option<&'a Image>, dim: f32 }
fn half(c: &mut Canvas, p: &Plan, s: &Skin, r: R, h: &Half) {
    let mid = r.y + r.h / 2.;
    let (y0, y1) = h.seen;
    if y1 - y0 < 0.3 || h.k <= 0. { return; }
    let flat = R::new(r.x - h.wider, mid - r.h / 2. * h.k, r.w + 2. * h.wider, r.h * h.k);
    c.save();
    c.clip(R::new(flat.x - 1., y0, flat.w + 2., y1 - y0), 0.);
    let (a, z) = if h.upper { (s.up[0], s.up[1]) } else { (s.down[0], s.down[1]) };
    let stops = if h.upper { [(0., a), (0.5, z)] } else { [(0.5, a), (1., z)] };
    c.gradient(flat, p.round, 180., &stops);
    if let Some(e) = s.edge { c.stroke(flat, p.round, 1., e); }
    match h.pic { Some(i) => { c.crisp(false); c.image_mask(i, flat, s.ink); c.crisp(true); } None => write(c, p, r, h.said, s.ink, s.mark) }
    if h.dim > 0. { c.fill(flat, p.round, BLACK.a(h.dim)); }
    // The free edge of a leaf on its way catches the light.
    if h.wider > 0. { let one = hair(c, 1.); c.fill(R::new(flat.x + p.round, if h.upper { y0 } else { y1 - one }, flat.w - 2. * p.round, one), 0., s.light); }
    c.restore();
}

impl Card for Flip {
    fn dress(&self, x: &Ctx, l: &mut Look) { super::soft::dress(x, l, "plain"); }
    fn hear(&mut self, x: &Ctx) {
        let (now, was) = (x.now.t, self.seen.replace(x.now.t));
        // Minutes that went by on the clock. After sleep, or when the clock was set, the figures just change.
        let by = was.map_or(0, |w| now.flat().div_euclid(MIN) - w.flat().div_euclid(MIN));
        if by != 0 || self.since(x).is_none() { self.fall = None; }
        let Some(was) = was.filter(|_| by == 1 && !x.d.calm) else { return };
        let (old, new, p) = (said(&was, x.d.settings.clock24), said(&now, x.d.settings.clock24), plan(x.size()));
        let near = |v: f32| (v * x.scale + 0.5).floor() / x.scale;
        let pics = [0, 1].map(|i| (old[i] != new[i]).then(|| {
            let r = p.leaves[i];
            let own = R::new(0., 0., near(r.right()) - near(r.x), near(r.bottom()) - near(r.y));
            [&old[i], &new[i]].map(|w| vt_draw::render(own.w, own.h, x.scale, |c| { c.crisp(true); write(c, &p, own, w, WHITE, 0.8); }))
        }));
        self.fall = Some(Fall { since: x.now.ms, size: x.size().to_owned(), scale: x.scale, pics: RefCell::new(pics) });
    }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) {
        let (t, h24, p, s) = (self.time(x), x.d.settings.clock24, plan(x.size()), skin(l));
        let words = said(&t, h24);
        let part = self.since(x).map(|n| n as f32 / FALL as f32);
        // The pictures are needed only while a leaf falls.
        if let (None, Some(f)) = (part, &self.fall) { *f.pics.borrow_mut() = [None, None]; }
        let pics = self.fall.as_ref().map(|f| f.pics.borrow());
        for (i, leaf) in p.leaves.iter().enumerate() {
            let r = c.snap(*leaf);
            let mid = r.y + r.h / 2.;
            let gap = c.snap(R::new(r.x, mid - GAP / 2., r.w, GAP));
            let (top, low) = (gap.y, gap.bottom());
            if l.shaded() { c.shadow(r, p.round, 7., 2., BLACK.a(if l.dark { 0.3 } else { 0.22 })); }
            // What lies behind a falling leaf reaches under its round corners; on clear glass it would shine through there and must not.
            let under = if l.mono { 0. } else { p.round };
            let still = |upper: bool, seen: (f32, f32), said, pic, dim| Half { upper, k: 1., wider: 0., seen, said, pic, dim };
            let pair = pics.as_ref().and_then(|p| p[i].as_ref()).zip(part);
            if let Some(([old, new], part)) = pair {
                let a = turned(part).to_radians();
                let (k, wider) = (a.cos().abs(), 2.4 * a.sin());
                let nothing = (String::new(), "");
                if a < std::f32::consts::FRAC_PI_2 {
                    let edge = c.snap(R::new(r.x, r.y, r.w, r.h / 2. * (1. - k))).bottom();
                    half(c, &p, &s, r, &still(true, (r.y, (edge + under).min(top)), &words[i], Some(new), 0.18 * k));
                    half(c, &p, &s, r, &still(false, (low, r.bottom()), &nothing, Some(old), 0.));
                    half(c, &p, &s, r, &Half { upper: true, k, wider, seen: (edge, top), said: &nothing, pic: Some(old), dim: 0.42 * (1. - k) });
                } else {
                    let edge = c.snap(R::new(r.x, mid, r.w, r.h / 2. * k)).bottom();
                    half(c, &p, &s, r, &still(true, (r.y, top), &words[i], Some(new), 0.));
                    half(c, &p, &s, r, &still(false, ((edge - under).max(low), r.bottom()), &nothing, Some(old), 0.3 * k));
                    half(c, &p, &s, r, &Half { upper: false, k, wider, seen: (low, edge), said: &words[i], pic: Some(new), dim: 0.3 * (1. - k) });
                }
            } else {
                half(c, &p, &s, r, &still(true, (r.y, top), &words[i], None, 0.));
                half(c, &p, &s, r, &still(false, (low, r.bottom()), &words[i], None, 0.));
            }
            // Dark between the halves, a little shade over it, a little light under it, and the pins on which the leaf hangs.
            let one = hair(c, 1.);
            c.fill(gap, 0., s.bed);
            c.fill(R::new(r.x, top - one, r.w, one), 0., s.shade);
            c.fill(R::new(r.x, low, r.w, one), 0., s.light);
            let (w, h) = (p.round * 0.26, p.round * 0.95);
            for px in [r.x, r.right() - w] { c.fill(R::new(px, mid - h / 2., w, h), w / 2., s.pin); }
        }
        if x.size() == "m" { mid(c, &date(&t), f(12., 500), 16., 132., 312., 16., l.ink2); }
    }
    fn key(&self, x: &Ctx) -> u64 { let t = self.time(x); hash(&(t.day(), t.h, t.min, x.d.settings.clock24, self.since(x), x.size(), x.word("colour"))) }
    /// While a leaf falls: at once. Else the next full minute.
    fn next(&self, x: &Ctx) -> Option<i64> { Some(if self.since(x).is_some() { x.now.ms } else { (x.now.ms.div_euclid(MIN) + 1) * MIN }) }
    fn names(&self, x: &Ctx) -> Vec<Name> {
        let ((w, h), t) = (super::board::css(x.size()), self.time(x));
        vec![say("clock", Role::Image, R::new(0., 0., w, h), format!("{}, {}", when::clock(&t, x.d.settings.clock24), date(&t)))]
    }
}
/// "Monday, 28 December"
fn date(t: &Wall) -> String { format!("{}, {} {}", t.name(), t.d, t.month()) }

#[cfg(test)]
mod tests {
    use super::*;
    use super::when::Now;
    use crate::widgets::Item;
    fn wall(d: u32, h: u32, min: u32, s: u32) -> Wall { Wall { y: 2026, m: 12, d, h, min, s } }
    /// Hears these times one after the other; says after each one which leaves fall.
    fn falls(d: &Data, times: &[Wall]) -> Vec<Option<[bool; 2]>> {
        let item = Item { id: "w1".into(), kind: "flip".into(), size: "s".into(), place: "desk".into(), x: 0, y: 0, opt: serde_json::json!({}) };
        let mut f = Flip::default();
        times.iter().map(|t| {
            let x = Ctx { item: &item, d, now: Now { ms: when::moment(t), t: *t }, mouse: None, press: None, scale: 1. };
            f.hear(&x);
            f.since(&x).map(|_| f.fall.as_ref().map_or([false; 2], |f| f.pics.borrow().each_ref().map(|p| p.is_some())))
        }).collect()
    }
    #[test]
    fn a_leaf_falls_only_when_one_minute_went_by() {
        let mut d = Data::default();
        assert_eq!(falls(&d, &[wall(28, 10, 9, 0), wall(28, 10, 9, 40), wall(28, 10, 10, 0)]), [None, None, Some([false, true])]);
        assert_eq!(falls(&d, &[wall(28, 10, 9, 0), wall(28, 10, 11, 0), wall(28, 10, 10, 0), wall(27, 10, 11, 0)]), [None; 4], "two minutes, back, and the same minute of another day");
        assert_eq!(falls(&d, &[wall(28, 12, 59, 58), wall(28, 13, 0, 0)])[1], Some([true, true]));
        assert_eq!(falls(&d, &[wall(28, 11, 59, 58), wall(28, 12, 0, 0)])[1], Some([true, true]), "AM becomes PM");
        d.settings.clock24 = true;
        assert_eq!(falls(&d, &[wall(28, 23, 59, 59), wall(29, 0, 0, 0)])[1], Some([true, true]));
        d.calm = true;
        assert_eq!(falls(&d, &[wall(28, 23, 59, 59), wall(29, 0, 0, 0)]), [None, None]);
    }
    #[test]
    fn it_moves_only_while_it_falls() {
        let item = Item { id: "w1".into(), kind: "flip".into(), size: "m".into(), place: "desk".into(), x: 0, y: 0, opt: serde_json::json!({}) };
        let (d, mut f, start) = (Data::default(), Flip::default(), when::moment(&wall(28, 10, 10, 0)));
        let at = |ms: i64| Ctx { item: &item, d: &d, now: Now::at(ms), mouse: None, press: None, scale: 1. };
        f.hear(&at(start - 20_000));
        assert_eq!(f.next(&at(start - 20_000)), Some(start));
        f.hear(&at(start + 5));
        for n in [5, 100, 454] { assert_eq!(f.next(&at(start + n)), Some(start + n)); }
        assert_ne!(f.key(&at(start + 100)), f.key(&at(start + 116)), "every picture of the fall is another one");
        for n in [455, 30_000] { assert_eq!(f.next(&at(start + n)), Some(start + MIN)); }
        assert_eq!(f.next(&at(start - 1000)), Some(start), "the clock was set back while it fell");
        vt_draw::render(344., 164., 1., |c| f.paint(c, &at(start + 455), &Look::new(Wish::default(), 0., None)));
        assert!(f.fall.is_some_and(|f| f.pics.borrow().iter().all(|p| p.is_none())), "the pictures are given back");
    }
    #[test]
    fn a_leaf_turns_without_a_jump() {
        let all: Vec<f32> = (0..=450).map(|n| turned(n as f32 / 450.)).collect();
        assert!(all[0] == 0. && (all[450] - 180.).abs() < 0.01 && all.iter().all(|a| (0. ..=180.01).contains(a)));
        assert!(all.windows(2).all(|w| (w[1] - w[0]).abs() < 0.8), "degrees in a ms");
    }
    #[test]
    fn the_words_on_the_leaves() {
        let two = |h, min, h24| said(&wall(28, h, min, 0), h24).map(|(s, half)| s + half);
        assert_eq!((two(13, 1, false), two(0, 0, false), two(9, 5, true)), (["1PM".into(), "01".into()], ["12AM".into(), "00".into()], ["09".into(), "05".into()]));
    }
}
