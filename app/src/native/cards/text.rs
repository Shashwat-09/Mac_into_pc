//! Reminders and Notes, after ui/widgets/faces/reminders.js, notes.js and text.css. Writing happens in the old page: a click there opens it.
use super::{kit::*, signs};
use crate::{native::desk::Why, widgets::Reminder};
use std::collections::HashMap;
use vt_draw::{Align, Canvas, Colour, Name, Role, R};

/// A row that is done stays so long, and takes so long to fold away.
const STAY: i64 = 2000;
const FOLD: i64 = 180;

/// One list, the same in every card. What was asked for is shown at once and taken back when the app says no.
#[derive(Default)]
pub struct Reminders {
    /// Asked for, not yet in the list that came: id -> done, and which click it was.
    wish: HashMap<String, (bool, u32)>,
    turn: u32,
    /// Ticked just now: id -> when it goes.
    stay: HashMap<String, i64>,
    /// What shows, in its order. `was`: where a row stood before the last change (none: it was not there), for `moved` ms.
    rows: Vec<Row>, was: HashMap<String, f32>, gone: Vec<(Reminder, f32)>, moved: i64,
    begun: bool, scroll: f32,
}
#[derive(Clone, Debug, PartialEq)]
struct Row { r: Reminder, done: bool }

struct Lay { x: f32, y: f32, high: f32, disc: f32, gap: f32, right: f32, low: f32, most: usize }
fn lay(size: &str, scale: f32) -> Lay {
    match size {
        "s" => Lay { x: 15., y: 39., high: 28., disc: 18., gap: 5., right: 150., low: 164., most: 4 },
        "m" => Lay { x: 121., y: 5., high: 38., disc: 21.5, gap: 9., right: 326., low: 164., most: 4 },
        _ => Lay { x: 17., y: 81. + hair_at(scale, 1.), high: 34., disc: 21.5, gap: 9., right: 326., low: 298., most: usize::MAX },
    }
}
impl Reminders {
    fn open(&self) -> usize { self.rows.iter().filter(|r| !r.done).count() }
    fn place(&self, i: usize, l: &Lay) -> f32 { l.y + i as f32 * l.high }
    fn most(&self, l: &Lay) -> f32 { (self.rows.len() as f32 * l.high - (l.low - l.y)).max(0.) }
    fn box_of(&self, i: usize, l: &Lay) -> R { R::new(l.x, self.place(i, l) - self.scroll + (l.high - 24.) / 2., 24., 24.) }
    const PLUS_M: R = R::new(88., 23.5, 22., 22.);
}
/// Only its size is needed for the small one: the plus stands before the number.
fn plus_s(c: &Canvas, open: usize) -> f32 { 146. - c.measure(&open.to_string(), &count(22.)) - 27. }
fn count(size: f32) -> vt_draw::Font { f(size, 700).em(-0.02).tabular() }

impl Card for Reminders {
    fn names(&self, x: &Ctx) -> Vec<Name> {
        let ((w, _), g, list) = (super::board::css(x.size()), lay(x.size(), x.scale), vt_draw::number_of("list"));
        let (seen, open) = (R::new(12., g.y, w - 24., g.low - g.y), self.open());
        let (name, count) = match x.size() { "s" => (R::new(18., 14., 90., 20.), R::new(110., 13., 36., 22.)), "m" => (R::new(18., 125., 92., 20.), R::new(18., 94.5, 92., 30.)), _ => (R::new(18., 48., 260., 20.), R::new(18., 18., 260., 30.)) };
        let mut out = vec![say("name", Role::Text, name, "Reminders"), say("count", Role::Text, count, format!("{open} open"))];
        let rest = open - self.rows.iter().take(g.most).filter(|r| !r.done).count();
        if rest > 0 { out.push(say("more", Role::Text, count, format!("{rest} more"))); }
        if let Some(s) = self.spots(x).into_iter().find(|s| matches!(s.act, Act::Edit(_))) { out.push(say("new", Role::Button, s.r, "New Reminder")); }
        if self.rows.is_empty() { out.push(words(seen, "No Reminders")); return out; }
        out.push(Name::new(list, Role::List, seen, "Reminders"));
        out.extend(self.rows.iter().enumerate().take(g.most).map(|(i, r)| {
            let line = R::new(g.x, self.place(i, &g) - self.scroll, g.right - g.x, g.high);
            say(("tick", &r.r.id), Role::Check, line.cut(&seen), &r.r.text).on(r.done).inside(list)
        }));
        out
    }
    /// Also one that is scrolled away.
    fn press(&self, number: u64, _: &Ctx) -> Option<Act> { self.rows.iter().find(|r| vt_draw::number_of(("tick", &r.r.id)) == number).map(|r| Act::Tick(r.r.id.clone())) }
    fn hear(&mut self, x: &Ctx) {
        let ms = x.now.ms;
        self.wish.retain(|id, w| x.d.reminders.iter().any(|r| r.id == *id && (r.done > 0) != w.0));
        let was: Vec<Row> = std::mem::take(&mut self.rows);
        let mut now = vec![];
        for r in &x.d.reminders {
            let done = self.wish.get(&r.id).map_or(r.done > 0, |w| w.0);
            if !done { self.stay.remove(&r.id); }
            // Done now, here or in another card: it stays for two seconds.
            else if was.iter().any(|o| o.r.id == r.id && !o.done) { self.stay.insert(r.id.clone(), ms + STAY); }
            if !done || self.stay.get(&r.id).is_some_and(|t| *t > ms) { now.push(Row { r: r.clone(), done }); }
        }
        self.stay.retain(|id, _| now.iter().any(|r| r.r.id == *id));
        let l = lay(x.size(), x.scale);
        let order = |l: &[Row]| l.iter().map(|r| r.r.id.clone()).collect::<Vec<_>>();
        if self.begun && order(&was) != order(&now) {
            self.was = was.iter().enumerate().map(|(i, r)| (r.r.id.clone(), self.place(i, &l))).collect();
            self.gone = was.iter().enumerate().filter(|(i, r)| *i < l.most && !now.iter().any(|n| n.r.id == r.r.id)).map(|(i, r)| (r.r.clone(), self.place(i, &l))).collect();
            self.moved = ms;
        }
        (self.rows, self.begun) = (now, true);
        self.scroll = self.scroll.min(self.most(&l));
    }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) {
        let blue = if l.mono || l.forced.is_some() { l.ink } else { l.of(Colour::hex(0x5ea0ff), Colour::hex(0x2c6ae0)) };
        let (disc, sign) = if l.mono { (l.fill, l.ink) } else { (Colour::hex(0x3478f6), WHITE) };
        let ring = if l.mono || l.forced.is_some() { l.ink } else { l.of(Colour::hex(0x8e8e93), Colour::hex(0x949499)) };
        let (tick, on) = match l.forced { Some(s) => (s.light, s.on_light), None if l.mono => (l.ink, Colour::hex(0x1c1c1e)), None => (Colour::hex(0x3478f6), WHITE) };
        let (n, name) = (self.open().to_string(), f(15., 600));
        let badge = |c: &mut Canvas, x: f32| { c.circle(x + 16.5, 34.5, 16.5, disc); signs::draw(c, "list", R::new(x + 7., 25., 19., 19.), sign); };
        let plus = |c: &mut Canvas, b: R| if x.mouse.is_some() { c.fill(b, 11., l.fill); c.symbol("plus", 11., b.x + 11., b.y + 11., l.ink); };
        match x.size() {
            "s" => {
                let left = plus_s(c, self.open());
                t(c, "Reminders", name, 18., 14., left - 23., 20., blue);
                plus(c, R::new(left, 13., 22., 22.));
                end(c, &n, count(22.), 80., 13., 66., 22., l.ink);
            }
            "m" => { badge(c, 18.); plus(c, Reminders::PLUS_M); t(c, &n, count(30.), 18., 94.5, 92., 30., l.ink); t(c, "Reminders", name, 18., 125., 92., 20., blue); }
            _ => {
                t(c, &n, count(30.), 18., 18., 260., 30., l.ink);
                t(c, "Reminders", name, 18., 48., 260., 20., blue);
                badge(c, 293.);
                let one = hair(c, 1.);
                c.fill(R::new(18., 77., 308., one), 0., l.line);
                c.symbol("plus", 13., 29., 318., blue);
                t(c, "New Reminder", f(13., 500), 50., 304., 270., 28., l.ink2);
            }
        }
        if self.rows.is_empty() && self.gone.is_empty() {
            let (say, k) = ("No Reminders", l.ink2);
            match x.size() { "s" => t(c, say, f(12., 400), 18., 41., 132., 16., k), "m" => mid(c, say, f(13., 400), 0., 74., 344., 16., k), _ => mid(c, say, f(13., 400), 18., 180., 308., 16., k) };
            return;
        }
        let g = lay(x.size(), x.scale);
        // How far the last change has come, softly at its end.
        let k = if l.calm { 1. } else { ((x.now.ms - self.moved) as f32 / FOLD as f32).clamp(0., 1.) };
        let k = 1. - (1. - k).powi(3);
        c.save();
        if x.size() == "l" { c.clip(R::new(12., g.y, 320., g.low - g.y), 0.); }
        let row = |c: &mut Canvas, r: &Reminder, done: bool, y: f32, hover: bool, dense: f32| {
            c.save();
            c.opacity(dense);
            let b = c.snap(R::new(g.x + (24. - g.disc) / 2., y + (g.high - g.disc) / 2., g.disc, g.disc));
            let (cx, cy) = b.mid();
            if done { c.circle(cx, cy, b.w / 2., tick); c.symbol("check", 11., cx, cy, on); }
            else { if hover { c.circle(cx, cy, b.w / 2., l.fill); } let wide = hair(c, 1.75); c.ring(cx, cy, b.w / 2., wide, 0., 1., ring); }
            let (left, k) = (g.x + 24. + g.gap, if done { l.ink2 } else { l.ink });
            let font = f(13., 400);
            if x.size() == "l" {
                let n = c.broken(&r.text, &font, g.right - left, 2).len() as f32;
                c.lines(&r.text, &font.line(16.), R::new(left, y + (g.high - 16. * n) / 2., g.right - left, 32.), k, Align::Left, 2);
            } else { t(c, &r.text, font, left, y + (g.high - 16.) / 2., g.right - left, 16., k); }
            c.restore();
        };
        if k < 1. { for (r, y) in &self.gone { row(c, r, true, *y - self.scroll, false, 1. - k); } }
        for (i, r) in self.rows.iter().enumerate().take(g.most) {
            let to = self.place(i, &g);
            let (y, dense) = match self.was.get(&r.r.id) { _ if k >= 1. => (to, 1.), Some(from) => (from + (to - from) * k, 1.), None => (to, k) };
            row(c, &r.r, r.done, y - self.scroll, x.hot(self.box_of(i, &g)), dense);
        }
        c.restore();
    }
    fn key(&self, x: &Ctx) -> u64 { hash(&(self.rows.iter().map(|r| (&r.r.id, &r.r.text, r.done)).collect::<Vec<_>>(), (x.now.ms - self.moved < FOLD).then_some(x.now.ms), self.scroll.to_bits())) }
    /// The end of a row that was ticked, and every picture while one folds away.
    fn next(&self, x: &Ctx) -> Option<i64> { if x.now.ms - self.moved < FOLD { return Some(x.now.ms + 1); } self.stay.values().min().map(|t| (*t).max(x.now.ms + 1)) }
    fn spots(&self, x: &Ctx) -> Vec<Spot> {
        let (g, id) = (lay(x.size(), x.scale), &x.item.id);
        let mut all: Vec<Spot> = self.rows.iter().enumerate().take(g.most).filter(|(i, _)| x.size() != "l" || (g.y - 12.0..g.low - 12.).contains(&self.box_of(*i, &g).y)).map(|(i, r)| Spot { r: self.box_of(i, &g), act: Act::Tick(r.r.id.clone()) }).collect();
        let write = Act::Edit(Why::Write(id.clone()));
        match x.size() {
            "s" => all.push(Spot { r: R::new(146. - 27. - 14. * self.open().to_string().len() as f32, 13., 22., 22.), act: write }),
            "m" => all.push(Spot { r: Reminders::PLUS_M, act: write }),
            _ => all.push(Spot { r: R::new(17., 304., 309., 28.), act: write }),
        }
        all
    }
    fn took(&mut self, a: &Act, x: &Ctx) {
        let Act::Tick(id) = a else { return };
        let Some(done) = self.rows.iter().find(|r| r.r.id == *id).map(|r| r.done) else { return };
        self.turn += 1;
        self.wish.insert(id.clone(), (!done, self.turn));
        self.hear(x);
    }
    fn done(&mut self, a: &Act, ok: bool, x: &Ctx) { if let (Act::Tick(id), false) = (a, ok) { self.wish.remove(id); self.hear(x); } }
    fn wheel(&mut self, by: f32, x: &Ctx) -> bool {
        if x.size() != "l" { return false; }
        let was = self.scroll;
        self.scroll = (self.scroll + by * 100.).clamp(0., self.most(&lay("l", x.scale)));
        was != self.scroll
    }
}

// ---------- Notes: dark ink on every paper ----------
#[derive(Default)]
pub struct Notes { scroll: f32 }
fn paper(name: &str, dark: bool) -> Colour {
    Colour::hex(match (name, dark) {
        ("blue", false) => 0xc2e0ff, ("green", false) => 0xc8edb9, ("pink", false) => 0xffd0dc, ("purple", false) => 0xe2d3ff, ("grey", false) => 0xe4e4e8, (_, false) => 0xffe689,
        ("blue", true) => 0x93c1ea, ("green", true) => 0xa2cf8e, ("pink", true) => 0xeba9bb, ("purple", true) => 0xc4adea, ("grey", true) => 0xb9b9bf, (_, true) => 0xe9c659,
    })
}
impl Notes {
    fn text(x: &Ctx) -> String { x.word("text").replace("\r\n", "\n").replace('\r', "\n") }
    fn font(x: &Ctx) -> vt_draw::Font { if x.opt("large").as_bool() == Some(true) { f(17., 500).line(22.) } else { f(13., 500).line(16.) } }
}
impl Card for Notes {
    /// A press opens the page in which one writes.
    fn names(&self, x: &Ctx) -> Vec<Name> {
        let ((w, h), text) = (super::board::css(x.size()), Notes::text(x));
        let n = say("note", Role::Field, R::new(16., 16., w - 32., h - 32.), "Note").press(true);
        vec![if text.is_empty() { n.help("Type a note…") } else { n.value(text) }]
    }
    fn ground(&self, x: &Ctx, l: &Look) -> Ground { Ground::Plate(if l.forced.is_some() { l.plate } else { paper(x.word("colour"), l.dark) }) }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) {
        let (w, h) = super::board::css(x.size());
        let r = R::new(0., 0., w, h);
        let own = !l.mono && l.forced.is_none();
        if own {
            // The paper lies over the edge of the card and has one of its own.
            c.fill(r, ROUND, paper(x.word("colour"), l.dark));
            c.gradient(r, ROUND, 170., &[(0., WHITE.a(0.22)), (0.55, WHITE.a(0.)), (0.55, BLACK.a(0.)), (1., BLACK.a(0.05))]);
            c.gradient(r, ROUND, 180., &[(0., BLACK.a(0.07)), (14. / h, BLACK.a(0.02)), (20. / h, BLACK.a(0.))]);
            c.stroke(r, ROUND, 0.5, BLACK.a(0.1));
        }
        let ink = Colour::hex(0x1d1d1f);
        let (ink, soft) = if own { (ink, ink.a(0.8)) } else { (l.ink, l.ink2) };
        let (text, font) = (Notes::text(x), Notes::font(x));
        if text.is_empty() { t(c, "Type a note…", font, 16., 16., w - 32., font.line, soft); return; }
        // Whole lines only, as many as there is room for.
        let room = ((h - 32.) / font.line).floor() * font.line;
        c.save();
        c.clip(R::new(10., 16., w - 20., room), 0.);
        let from = (self.scroll / font.line).floor() as usize;
        for (i, (s, _)) in c.broken(&text, &font, w - 32., 4000).into_iter().enumerate().skip(from).take((room / font.line) as usize + 1) {
            t(c, &s, font, 16., 16. + i as f32 * font.line - self.scroll, w - 32. + 1., font.line, ink);
        }
        c.restore();
    }
    fn key(&self, x: &Ctx) -> u64 { hash(&(x.item.opt.to_string(), self.scroll.to_bits())) }
    fn spots(&self, x: &Ctx) -> Vec<Spot> { let (w, h) = super::board::css(x.size()); vec![Spot { r: R::new(16., 16., w - 32., h - 32.), act: Act::Edit(Why::Write(x.item.id.clone())) }] }
    fn wheel(&mut self, by: f32, x: &Ctx) -> bool {
        let ((w, h), font, text) = (super::board::css(x.size()), Notes::font(x), Notes::text(x));
        let mut lines = 0;
        let _ = vt_draw::render(1., 1., x.scale, |c| lines = c.broken(&text, &font, w - 32., 4000).len());
        let room = ((h - 32.) / font.line).floor() * font.line;
        let was = self.scroll;
        self.scroll = (self.scroll + by * 100.).clamp(0., (lines as f32 * font.line - room).max(0.));
        was != self.scroll
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{board::tests::item, when::Now};
    fn list(done: [i64; 3]) -> Data { Data { reminders: done.iter().enumerate().map(|(i, d)| Reminder { id: format!("r{i}"), text: format!("Thing {i}"), done: *d }).collect(), ..Default::default() } }
    fn at<'a>(i: &'a crate::widgets::Item, d: &'a Data, ms: i64) -> Ctx<'a> { Ctx { item: i, d, now: Now { ms, ..Default::default() }, mouse: None, press: None, scale: 1.5 } }
    #[test]
    fn a_ticked_one_stays_for_two_seconds() {
        let (i, mut d, mut r) = (item("w", "reminders", "s", 0, 0), list([0, 0, 5]), Reminders::default());
        r.hear(&at(&i, &d, 1000));
        assert_eq!((r.rows.len(), r.open(), r.next(&at(&i, &d, 1000))), (2, 2, None), "one that was done long ago does not show");
        let tick = Act::Tick("r0".into());
        r.took(&tick, &at(&i, &d, 1000));
        assert_eq!((r.rows.len(), r.open(), r.next(&at(&i, &d, 1000))), (2, 1, Some(3000)), "shown at once");
        d.reminders[0].done = 1;
        r.hear(&at(&i, &d, 1100));
        assert_eq!((r.rows.len(), r.next(&at(&i, &d, 1100))), (2, Some(3000)));
        r.hear(&at(&i, &d, 3000));
        assert_eq!((r.rows.len(), r.gone.len()), (1, 1));
        assert_eq!((r.next(&at(&i, &d, 3010)), r.next(&at(&i, &d, 3000 + FOLD))), (Some(3011), None), "it folds away, then nothing moves");
    }
    #[test]
    fn taken_back_when_the_app_says_no() {
        let (i, d, mut r) = (item("w", "reminders", "m", 0, 0), list([0, 0, 0]), Reminders::default());
        r.hear(&at(&i, &d, 0));
        let tick = Act::Tick("r1".into());
        r.took(&tick, &at(&i, &d, 10));
        assert_eq!(r.open(), 2);
        r.done(&tick, false, &at(&i, &d, 50));
        assert_eq!((r.open(), r.rows.len(), r.stay.len()), (3, 3, 0));
    }
}
