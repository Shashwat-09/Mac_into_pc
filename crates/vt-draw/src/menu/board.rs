//! What a menu does: where its boxes and lines are, and what mouse and keys change. No window in here, so all of it can be tested.
use super::{Anchor, Item, Kind};
use crate::{Font, R};

/// Milliseconds a second menu stays while the mouse crosses other lines on its way there.
pub const GRACE: f64 = 220.;
/// Above, below and beside the lines.
const PAD: f32 = 5.;

const TAB: u16 = 9;
const ENTER: u16 = 13;
const ESC: u16 = 27;
const SPACE: u16 = 32;
const END: u16 = 35;
const HOME: u16 = 36;
const LEFT: u16 = 37;
const UP: u16 = 38;
const RIGHT: u16 = 39;
const DOWN: u16 = 40;

/// The measures of the three kinds of menu, from their css.
#[derive(Clone, Copy)]
pub struct Sizes { pub left: f32, pub ticked: f32, pub right: f32, pub gap: f32, pub least: f32, pub most: f32, pub rule: (f32, f32), pub head: f32, pub keys: f32, pub arrow: f32, pub beside: f32, pub sign: f32 }
pub fn sizes(a: Anchor) -> Sizes {
    match a {
        // ui/panel/menus.css
        Anchor::Bar => Sizes { left: 11., ticked: 24., right: 13., gap: 7.5, least: 120., most: 420., rule: (5., 11.), head: 21., keys: 22., arrow: 10.74, beside: 1., sign: 14. },
        // ui/dock.css
        Anchor::Dock => Sizes { left: 9., ticked: 24., right: 9., gap: 8., least: 200., most: 340., rule: (4., 10.), head: 22., keys: 8., arrow: 10., beside: 3., sign: 14. },
        // ui/desktop.css
        Anchor::Point => Sizes { left: 9., ticked: 25., right: 9., gap: 8., least: 200., most: 340., rule: (5., 9.), head: 21., keys: 26., arrow: 9., beside: 2., sign: 13. },
    }
}
pub fn font(a: Anchor, dark: bool) -> Font { if a == Anchor::Bar { Font::new(13., if dark { 400 } else { 500 }).em(-0.02) } else { Font::new(13., 500).em(0.) } } // a button of html does not take over the spacing of the page
pub fn head_font(a: Anchor) -> Font { Font { spacing: if a == Anchor::Bar { -0.26 } else { -0.065 }, ..Font::new(11., 600) } }

/// One box of lines. `r`: css px of the screen; `rows`: from its upper left corner, before scrolling.
pub struct Level { pub items: Vec<Item>, pub r: R, pub rows: Vec<R>, pub hot: Option<(usize, usize)>, pub scroll: f32, pub tall: f32, pub ticks: bool, pub from: usize }
impl Level {
    pub fn scrolls(&self) -> bool { self.tall > self.r.h + 0.5 }
    /// The scroll bar takes its place from the lines.
    fn narrow(&mut self) { if self.scrolls() { for r in &mut self.rows { r.w = self.r.w - 2. * PAD - 9.; } } }
    /// Where a line is seen on the screen.
    pub fn seen(&self, i: usize) -> R { self.rows[i].moved(self.r.x, self.r.y - self.scroll) }
    fn can(&self, i: usize) -> bool { let i = &self.items[i]; i.enabled && matches!(i.kind, Kind::Item | Kind::Sub(_) | Kind::Dots(_)) }
    fn find(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        if !self.r.has(x, y) { return None; }
        let i = (0..self.rows.len()).find(|i| self.seen(*i).has(x, y))?;
        if let Kind::Dots(d) = &self.items[i].kind { let n = ((x - self.seen(i).x - 4.) / 24.).floor(); return (n >= 0. && (n as usize) < d.len()).then_some((i, n as usize)); }
        Some((i, 0))
    }
    /// Scrolls so that the line is seen.
    fn show(&mut self, i: usize) {
        let r = self.rows[i];
        if r.y - PAD < self.scroll { self.scroll = r.y - PAD; } else if r.bottom() + PAD > self.scroll + self.r.h { self.scroll = r.bottom() + PAD - self.r.h; }
        self.scroll = self.scroll.clamp(0., (self.tall - self.r.h).max(0.));
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act { None, Redraw, /** The boxes are others now. */ Boxes, Choose(u32), Close, /** The menu beside this one: true is the right one. */ Turn(bool) }

pub struct Board { pub look: Anchor,
    /// The menu with the places of all its second menus: one plate of glass, whose tint is chosen for all of it.
    pub plate: R,
    pub levels: Vec<Level>, screen: R, font: Font, wide: f32, slim: bool, wait: Option<(f64, Option<usize>)>, pub by_keys: bool,
    /// The box in which mouse or keys are; more than there are: in none.
    pub at: usize }

type Measure<'a> = &'a dyn Fn(&str, &Font) -> f32;

impl Board {
    /// `screen`: in css px, its corner is 0, 0. `at`: see `Anchor`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(items: Vec<Item>, look: Anchor, at: (f32, f32), screen: R, dark: bool, wide: f32, slim: bool, measure: Measure) -> Board {
        let mut b = Board { look, plate: R::default(), levels: vec![], screen, font: font(look, dark), wide, slim, wait: None, by_keys: false, at: usize::MAX };
        let mut l = b.level(items, 0, wide, measure);
        let (w, h) = (l.r.w, l.tall);
        match look {
            Anchor::Bar => {
                // The second menus get their place before they open, so that nothing moves then.
                let more = l.items.iter().filter_map(|i| if let Kind::Sub(s) = &i.kind { Some(b.level(s.clone(), 0, 0., measure).r.w + sizes(look).beside) } else { None }).fold(0., f32::max);
                let x = at.0.min(screen.w - w - more - 5.).max(5.);
                l.r = R::new(x, at.1, w, h.min((screen.h - 5. - at.1).max(60.)));
            }
            Anchor::Dock => {
                let h = h.min((at.1 - 8.).max(60.));
                l.r = R::new((at.0 - w / 2.).min(screen.w - w - 8.).max(8.).round(), at.1 - h, w, h);
            }
            Anchor::Point => l.r = b.put(at.0, at.1, w, h, at.0, None),
        }
        l.narrow();
        b.levels.push(l);
        let main = &b.levels[0];
        b.plate = (0..main.items.len()).filter(|i| main.can(*i)).filter_map(|i| if let Kind::Sub(s) = &main.items[i].kind { let l = b.level(s.clone(), i, 0., measure); Some(b.beside(main.r, main.seen(i), l.r.w, l.tall)) } else { None }).fold(main.r, |a, r| a.with(&r));
        b
    }
    /// The place of a second menu beside a line.
    fn beside(&self, main: R, row: R, w: f32, h: f32) -> R {
        let s = sizes(self.look);
        let low = self.screen.h - if self.look == Anchor::Dock { 8. } else { 6. };
        if self.look == Anchor::Point { return self.put(row.right() + s.beside, row.y - PAD, w, h, row.x - s.beside, None); }
        let right = main.right() + s.beside;
        let x = if right + w > self.screen.w - 5. { (main.x - s.beside - w).max(5.) } else { right };
        // That of the dock does not reach lower than the menu itself.
        let low = if self.look == Anchor::Dock && h <= main.bottom() - 8. { main.bottom() } else { low };
        R::new(x, (row.y - PAD).min(low - h).max(6.), w, h.min(low - 6.))
    }
    /// As `put` in ui/finder/menu.js: 6 px from the edges; to the left when there is no room at the right.
    fn put(&self, x: f32, y: f32, w: f32, h: f32, right: f32, above: Option<f32>) -> R {
        let (sw, sh) = (self.screen.w, self.screen.h);
        let h = h.min(sh - 12.);
        let x = if x + w > sw - 6. { right - w } else { x };
        let y = if y + h > sh - 6. { above.filter(|a| a - h > 6.).map_or(sh - 6. - h, |a| a - h) } else { y };
        R::new(x.min(sw - w - 6.).max(6.), y.max(6.), w, h)
    }
    /// Lays out the lines of one box; its place comes later.
    fn level(&self, items: Vec<Item>, from: usize, wide: f32, measure: Measure) -> Level {
        // Lines at the ends or two in a row say nothing.
        let mut kept: Vec<Item> = vec![];
        for i in items { if !matches!(i.kind, Kind::Line) || kept.last().is_some_and(|l| !matches!(l.kind, Kind::Line)) { kept.push(i); } }
        while kept.last().is_some_and(|l| matches!(l.kind, Kind::Line)) { kept.pop(); }
        let s = sizes(self.look);
        let ticks = kept.iter().any(|i| i.checked.is_some() || i.low);
        let (mut words, mut ends, mut whole, mut y) = (0f32, 0f32, 0f32, PAD);
        let mut rows = vec![];
        for i in &kept {
            let high = match &i.kind {
                Kind::Item | Kind::Sub(_) => {
                    words = words.max(self.label(i, ticks) + measure(&i.text, &self.font));
                    ends = ends.max(if matches!(i.kind, Kind::Sub(_)) { s.arrow } else if i.keys.is_empty() { 0. } else { measure(&i.keys, &self.font) });
                    24.
                }
                Kind::Line => 1. + 2. * s.rule.0,
                Kind::Head => { whole = whole.max(if self.look == Anchor::Dock { 24. } else { 10. } + measure(&i.text, &head_font(self.look)) + 10.); s.head }
                Kind::Dots(d) => { whole = whole.max(8. + 24. * d.len() as f32); 26. }
            };
            rows.push(R::new(PAD, y, 0., high));
            y += high;
        }
        let w = if self.look == Anchor::Bar {
            // As `widthOf` in ui/panel/menu.js.
            let sides = 2. * PAD + s.right;
            let least = words + if ends > 0. { 20. + ends } else { 0. } + sides;
            let mac = if wide > 0. { wide } else { words + if ends > 0. { 47. + ends } else { 4. } + sides };
            s.least.max(if words > 0. { 0. } else { whole + 10. }).max(s.most.min(least.max(mac))).ceil()
        } else {
            let least = if self.look == Anchor::Dock && !self.levels.is_empty() { 180. } else { s.least };
            (whole.max(words + if ends > 0. { s.keys + ends } else { 0. } + s.right) + 2. * PAD).clamp(least, s.most)
        };
        for r in &mut rows { r.w = w - 2. * PAD; }
        Level { r: R::new(0., 0., w, y + PAD), tall: y + PAD, items: kept, rows, hot: None, scroll: 0., ticks, from }
    }
    pub fn slim(&self) -> bool { self.slim }
    /// Where the words of a line begin, from its left edge.
    pub fn label(&self, i: &Item, ticks: bool) -> f32 {
        let s = sizes(self.look);
        let left = if !ticks { s.left } else if self.look == Anchor::Bar && i.checked.is_some() { 24.5 } else { s.ticked };
        left + self.sign_room(i)
    }
    /// What the sign before the words takes, with the gap behind it.
    pub fn sign_room(&self, i: &Item) -> f32 {
        let s = sizes(self.look);
        if i.picture.is_some() { 18. + s.gap } else if i.dot.is_some() { 12. + s.gap } else if !i.has_sign() { 0. }
        else if self.look == Anchor::Point { if i.drawn() { 14. + s.gap } else { s.sign - 2. + s.gap } } else if self.slim && i.drawn() { 11. + s.gap } else { 18. + s.gap }
    }

    /// Other lines in the same menu: it keeps its corner, the marked line and what is open.
    pub fn set(&mut self, items: Vec<Item>, at: (f32, f32), dark: bool, measure: Measure) -> Act {
        let name = |l: &Level, i: usize| l.items.get(i).map(|i| (i.id, i.text.clone()));
        let was: Vec<_> = self.levels.iter().map(|l| (l.hot.and_then(|h| name(l, h.0).map(|n| (n, h.1))), l.scroll)).collect();
        let open: Vec<_> = (1..self.levels.len()).map(|n| name(&self.levels[n - 1], self.levels[n].from)).collect();
        let (left, wait, keys, here) = (self.levels[0].r.x, self.wait, self.by_keys, self.at);
        let mut b = Board::new(items, self.look, at, self.screen, dark, self.wide, self.slim, measure);
        if self.look != Anchor::Dock { b.levels[0].r.x = left.min(self.screen.w - b.levels[0].r.w - 5.).max(5.); }
        for n in 0..was.len() {
            let find = |l: &Level, w: &(u32, String)| (0..l.items.len()).find(|i| l.can(*i) && (l.items[*i].id, &l.items[*i].text) == (w.0, &w.1));
            if n > 0 {
                let Some(i) = open[n - 1].as_ref().and_then(|o| find(&b.levels[n - 1], o)) else { break };
                if b.open_sub(n - 1, i, false, measure) != Act::Boxes || b.levels.len() != n + 1 { break; }
            }
            let l = &mut b.levels[n];
            l.scroll = was[n].1.clamp(0., (l.tall - l.r.h).max(0.));
            l.hot = was[n].0.as_ref().and_then(|(w, d)| find(l, w).map(|i| (i, *d)));
        }
        (b.wait, b.by_keys, b.at) = (wait.filter(|_| b.levels.len() == was.len()), keys, here);
        *self = b;
        Act::Boxes
    }

    // ---------- second menus ----------

    fn open_sub(&mut self, lv: usize, i: usize, first: bool, measure: Measure) -> Act {
        if self.levels.get(lv + 1).is_none_or(|s| s.from != i) {
            let Kind::Sub(items) = &self.levels[lv].items[i].kind else { return Act::None };
            let items = items.clone();
            self.levels.truncate(lv + 1);
            let mut l = self.level(items, i, 0., measure);
            l.r = self.beside(self.levels[lv].r, self.levels[lv].seen(i), l.r.w, l.tall);
            l.narrow();
            self.levels.push(l);
        }
        self.levels[lv].hot = Some((i, 0));
        self.wait = None;
        if first { self.by_keys = true; self.at = lv + 1; self.step(lv + 1, 1, None); }
        Act::Boxes
    }
    fn shut_sub(&mut self, lv: usize) -> Act { self.wait = None; if self.levels.len() > lv + 1 { self.levels.truncate(lv + 1); Act::Boxes } else { Act::None } }

    // ---------- mouse ----------

    /// The mouse is there, css px of the screen.
    pub fn over(&mut self, x: f32, y: f32, now: f64, measure: Measure) -> Act {
        self.by_keys = false;
        let Some(lv) = (0..self.levels.len()).rev().find(|l| self.levels[*l].r.has(x, y)) else { return self.left() };
        let found = self.levels[lv].find(x, y).filter(|f| self.levels[lv].can(f.0));
        self.at = lv;
        if lv + 1 == self.levels.len() { self.wait = None; }
        let was = std::mem::replace(&mut self.levels[lv].hot, found);
        for l in &mut self.levels[lv + 1..] { l.hot = None; }
        // All that led here is marked again.
        for l in 0..lv { self.levels[l].hot = Some((self.levels[l + 1].from, 0)); }
        let open = self.levels.get(lv + 1).map(|l| l.from);
        let sub = found.map(|f| f.0).filter(|i| matches!(self.levels[lv].items[*i].kind, Kind::Sub(_)));
        let mut act = if was != found { Act::Redraw } else { Act::None };
        match (sub, open) {
            (Some(i), Some(o)) if i == o => self.wait = None,
            (Some(i), None) => act = self.open_sub(lv, i, false, measure),
            // On its way to the second menu the mouse crosses other lines: they wait a moment.
            (_, Some(_)) => if self.wait.is_none() || self.wait.is_some_and(|w| w.1 != sub) { self.wait = Some((now + GRACE, sub)) },
            (None, None) => self.wait = None,
        }
        act
    }
    /// The mouse is beside the menu.
    pub fn left(&mut self) -> Act {
        if self.by_keys { return Act::None; }
        self.wait = None;
        self.at = usize::MAX;
        // The line whose second menu is open stays marked.
        let mut act = Act::None;
        for l in 0..self.levels.len() {
            let keep = self.levels.get(l + 1).map(|s| (s.from, 0));
            if self.levels[l].hot != keep { self.levels[l].hot = keep; act = Act::Redraw; }
        }
        act
    }
    /// When `tick` has something to do.
    pub fn waits(&self) -> Option<f64> { self.wait.map(|w| w.0) }
    /// The line there, when it can be chosen.
    pub fn line(&self, x: f32, y: f32) -> Option<&Item> {
        let l = self.levels.iter().rev().find(|l| l.r.has(x, y))?;
        l.find(x, y).filter(|f| l.can(f.0)).map(|f| &l.items[f.0])
    }
    pub fn tick(&mut self, now: f64, measure: Measure) -> Act {
        let Some((_, to)) = self.wait.filter(|w| now >= w.0) else { return Act::None };
        let lv = if self.at < self.levels.len() { self.at } else { self.levels.len().saturating_sub(2) };
        match to { Some(i) => self.open_sub(lv, i, false, measure), None => self.shut_sub(lv) }
    }
    /// A button was let go there.
    pub fn click(&mut self, x: f32, y: f32, measure: Measure) -> Act {
        let Some(lv) = (0..self.levels.len()).rev().find(|l| self.levels[*l].r.has(x, y)) else { return Act::None };
        match self.levels[lv].find(x, y) { Some(f) if self.levels[lv].can(f.0) => self.pick(lv, f, false, measure), _ => Act::None }
    }
    /// A line is asked for by a screen reader, also one that is scrolled out of sight. One whose second menu is open closes that.
    pub fn press(&mut self, lv: usize, at: (usize, usize), measure: Measure) -> Act {
        if self.levels.get(lv).is_none_or(|l| at.0 >= l.items.len() || !l.can(at.0)) { return Act::None; }
        self.at = lv;
        if self.levels.get(lv + 1).is_some_and(|s| s.from == at.0) { return self.shut_sub(lv); }
        self.levels[lv].hot = Some(at);
        self.pick(lv, at, true, measure)
    }
    pub fn wheel(&mut self, x: f32, y: f32, by: f32) -> Act {
        let Some(l) = self.levels.iter_mut().rev().find(|l| l.r.has(x, y)) else { return Act::None };
        let to = (l.scroll + by * 72.).clamp(0., (l.tall - l.r.h).max(0.));
        if to == l.scroll { return Act::None; }
        l.scroll = to;
        Act::Redraw
    }
    fn pick(&mut self, lv: usize, (i, n): (usize, usize), keys: bool, measure: Measure) -> Act {
        match &self.levels[lv].items[i].kind {
            Kind::Sub(_) => self.open_sub(lv, i, keys, measure),
            Kind::Dots(d) => d.get(n).map_or(Act::None, |d| Act::Choose(d.id)),
            Kind::Item => Act::Choose(self.levels[lv].items[i].id),
            _ => Act::None,
        }
    }

    // ---------- keys ----------

    /// The box that has the keys: the last one with a marked line, else the first.
    fn keyed(&self) -> usize { (0..self.levels.len()).rev().find(|l| self.levels[*l].hot.is_some()).unwrap_or(0) }
    /// To the next line that can be chosen, from `from` or from the marked one.
    fn step(&mut self, lv: usize, by: isize, from: Option<isize>) {
        let l = &mut self.levels[lv];
        let n = l.items.len() as isize;
        let start = from.unwrap_or_else(|| l.hot.map_or(if by > 0 { -1 } else { n }, |h| h.0 as isize));
        let to = (1..=n).map(|k| (start + by * k).rem_euclid(n)).find(|i| l.can(*i as usize));
        if let Some(i) = to { l.hot = Some((i as usize, 0)); l.show(i as usize); }
    }
    /// `letter`: what the key writes.
    pub fn key(&mut self, vk: u16, letter: Option<char>, measure: Measure) -> Act {
        let lv = self.keyed();
        let hot = self.levels[lv].hot;
        self.by_keys = true;
        self.at = lv;
        let dots = hot.and_then(|(i, n)| if let Kind::Dots(d) = &self.levels[lv].items[i].kind { Some((i, n, d.len())) } else { None });
        match vk {
            DOWN | UP | HOME | END => {
                // A second menu that only the mouse had opened goes.
                let shut = self.shut_sub(lv);
                let n = self.levels[lv].items.len() as isize;
                match vk { DOWN => self.step(lv, 1, None), UP => self.step(lv, -1, None), HOME => self.step(lv, 1, Some(-1)), _ => self.step(lv, -1, Some(n)) }
                if shut == Act::None { Act::Redraw } else { shut }
            }
            LEFT | RIGHT if dots.is_some() => {
                let Some((i, n, all)) = dots else { return Act::None };
                self.levels[lv].hot = Some((i, if vk == LEFT { n.saturating_sub(1) } else { (n + 1).min(all - 1) }));
                Act::Redraw
            }
            RIGHT => match hot { Some((i, _)) if matches!(self.levels[lv].items[i].kind, Kind::Sub(_)) => self.open_sub(lv, i, true, measure), _ => Act::Turn(true) },
            LEFT if lv > 0 => { self.at = lv - 1; self.levels[lv - 1].hot = Some((self.levels[lv].from, 0)); self.shut_sub(lv - 1) }
            LEFT => Act::Turn(false),
            ESC if lv > 0 && self.look == Anchor::Bar => { self.at = lv - 1; self.levels[lv - 1].hot = Some((self.levels[lv].from, 0)); self.shut_sub(lv - 1) }
            ESC | TAB => Act::Close,
            ENTER | SPACE => hot.map_or(Act::None, |h| self.pick(lv, h, true, measure)),
            _ => {
                let Some(c) = letter.and_then(|c| c.to_lowercase().next()) else { return Act::None };
                let l = &self.levels[lv];
                let (n, at) = (l.items.len(), hot.map_or(l.items.len() - 1, |h| h.0));
                let Some(i) = (1..=n).map(|k| (at + k) % n).find(|i| l.can(*i) && l.items[*i].text.to_lowercase().starts_with(c)) else { return Act::None };
                let shut = self.shut_sub(lv);
                self.levels[lv].hot = Some((i, 0));
                self.levels[lv].show(i);
                if shut == Act::None { Act::Redraw } else { shut }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SCREEN: R = R { x: 0., y: 0., w: 1000., h: 700. };
    /// Every letter is 7 wide: the tests do not depend on a font.
    fn seven(s: &str, _: &Font) -> f32 { s.chars().count() as f32 * 7. }
    fn board(look: Anchor, at: (f32, f32), items: Vec<Item>) -> Board { Board::new(items, look, at, SCREEN, true, 0., false, &seven) }
    fn items() -> Vec<Item> {
        vec![Item::new("Open", 1), Item::new("Off", 2).off(true), Item::line(), Item::sub("More", vec![Item::new("One", 31), Item::new("Two", 32), Item::sub("Deep", vec![Item::new("Last", 331)])]), Item::new("Copy", 4), Item::new("Close", 5)]
    }
    fn marked(b: &Board) -> Vec<Option<usize>> { b.levels.iter().map(|l| l.hot.map(|h| h.0)).collect() }

    #[test]
    fn it_stays_on_the_screen() {
        let b = board(Anchor::Point, (100., 80.), items());
        assert_eq!(b.levels[0].r, R::new(100., 80., 200., 10. + 5. * 24. + 11.));
        // Near the corner: to the left of the pointer, and up from the edge.
        let r = board(Anchor::Point, (990., 690.), items()).levels[0].r;
        assert_eq!((r.right(), r.bottom()), (990., 694.));
        assert_eq!(board(Anchor::Point, (150., 0.), items()).levels[0].r.y, 6.);
        // The dock: the middle of the lower edge, 8 from the sides.
        let r = board(Anchor::Dock, (500., 600.), items()).levels[0].r;
        assert_eq!((r.x, r.bottom(), r.w), (400., 600., 200.));
        assert_eq!(board(Anchor::Dock, (20., 600.), items()).levels[0].r.x, 8.);
        // The bar: so far to the left that its second menus have room beside it.
        let b = board(Anchor::Bar, (980., 36.), items());
        assert!(b.levels[0].r.right() + 1. + 120. <= 995.5 && b.plate.right() <= 995.5, "{:?} {:?}", b.levels[0].r, b.plate);
        // Higher than the screen: it scrolls, and a marked line is always seen.
        let mut b = board(Anchor::Point, (10., 10.), (0..60).map(|i| Item::new(format!("Line {i}"), i)).collect());
        let l = &b.levels[0];
        assert!(l.scrolls() && l.r.y == 6. && l.r.bottom() == 694.);
        b.key(UP, None, &seven);
        assert_eq!(marked(&b), [Some(59)]);
        let l = &b.levels[0];
        assert!(l.seen(59).bottom() <= l.r.bottom() && l.scroll == l.tall - l.r.h);
        assert_eq!(b.wheel(50., 50., -100.), Act::Redraw);
        assert_eq!(b.levels[0].scroll, 0.);
    }

    #[test]
    fn widths_are_those_of_the_pages() {
        let bar = |wide, keys: &str| Board::new(vec![Item::new("0123456789", 1).keys(keys)], Anchor::Bar, (10., 36.), SCREEN, true, wide, false, &seven).levels[0].r.w;
        assert_eq!(bar(0., ""), 120.); // never less
        assert_eq!(bar(0., "Ctrl+C"), 11. + 70. + 47. + 42. + 23.);
        assert_eq!(bar(251., "Ctrl+C"), 251.); // as on the Mac when that is enough
        assert_eq!(bar(150., "Ctrl+C"), 11. + 70. + 20. + 42. + 23.); // and as narrow as it can be when it is not
        assert_eq!(board(Anchor::Point, (0., 0.), vec![Item::new("x".repeat(90), 1)]).levels[0].r.w, 340.);
        // Rules at the ends or beside each other say nothing.
        assert_eq!(board(Anchor::Point, (0., 0.), vec![Item::line(), Item::new("a", 1), Item::line(), Item::line(), Item::new("b", 2), Item::line()]).levels[0].items.len(), 3);
    }

    #[test]
    fn keys_go_through_it() {
        let mut b = board(Anchor::Point, (100., 80.), items());
        let key = |b: &mut Board, k: u16| b.key(k, None, &seven);
        key(&mut b, DOWN); assert_eq!(marked(&b), [Some(0)]);
        key(&mut b, DOWN); assert_eq!(marked(&b), [Some(3)], "over the grey one and the rule");
        assert_eq!(key(&mut b, RIGHT), Act::Boxes); assert_eq!(marked(&b), [Some(3), Some(0)]);
        key(&mut b, UP); assert_eq!(marked(&b), [Some(3), Some(2)], "around the end");
        assert_eq!(key(&mut b, ENTER), Act::Boxes); assert_eq!(marked(&b), [Some(3), Some(2), Some(0)]);
        assert_eq!(key(&mut b, ENTER), Act::Choose(331));
        assert_eq!(key(&mut b, LEFT), Act::Boxes); assert_eq!(marked(&b), [Some(3), Some(2)]);
        key(&mut b, LEFT); assert_eq!(marked(&b), [Some(3)]);
        assert_eq!(key(&mut b, LEFT), Act::Turn(false));
        key(&mut b, END); assert_eq!(marked(&b), [Some(5)]);
        assert_eq!(key(&mut b, RIGHT), Act::Turn(true));
        key(&mut b, HOME); assert_eq!(marked(&b), [Some(0)]);
        // Letters: from one to the next that begins with it.
        for want in [4, 5, 4] { b.key(0x43, Some('C'), &seven); assert_eq!(marked(&b), [Some(want)]); }
        assert_eq!(b.key(0x5A, Some('Z'), &seven), Act::None);
        assert_eq!(b.key(ESC, None, &seven), Act::Close);
        // In the menu bar Esc first closes the second menu.
        let mut b = board(Anchor::Bar, (100., 36.), items());
        for k in [DOWN, DOWN, RIGHT] { b.key(k, None, &seven); }
        assert_eq!(b.key(ESC, None, &seven), Act::Boxes);
        assert_eq!((marked(&b), b.key(ESC, None, &seven)), (vec![Some(3)], Act::Close));
    }

    #[test]
    fn the_mouse_may_cross_other_lines_on_its_way() {
        let mut b = board(Anchor::Point, (100., 80.), items());
        let line = |b: &Board, l: usize, i: usize| b.levels[l].seen(i).mid();
        let (x, y) = line(&b, 0, 3);
        assert_eq!(b.over(x, y, 0., &seven), Act::Boxes); // opens at once
        let sub = b.levels[1].r;
        assert_eq!((sub.x, sub.y), (100. + 195. + 2., b.levels[0].seen(3).y - 5.));
        // Slanting down over "Copy": the second menu stays for a moment, and for good once the mouse is in it.
        let (x, y) = line(&b, 0, 4);
        b.over(x, y, 10., &seven);
        assert_eq!((b.levels.len(), b.waits()), (2, Some(10. + GRACE)));
        assert_eq!(b.tick(200., &seven), Act::None);
        let (x, y) = line(&b, 1, 1);
        b.over(x, y, 210., &seven);
        assert_eq!((b.waits(), marked(&b)), (None, vec![Some(3), Some(1)]));
        assert_eq!(b.click(x, y, &seven), Act::Choose(32));
        // Resting on another line closes it.
        let (x, y) = line(&b, 0, 4);
        b.over(x, y, 300., &seven);
        assert_eq!((b.tick(300. + GRACE, &seven), b.levels.len()), (Act::Boxes, 1));
        // The grey one is neither marked nor chosen.
        let (x, y) = line(&b, 0, 1);
        b.over(x, y, 900., &seven);
        assert_eq!((marked(&b), b.click(x, y, &seven)), (vec![None], Act::None));
        assert_eq!(b.click(5., 5., &seven), Act::None);
        // A second menu without room at the right stands at the left.
        let mut b = board(Anchor::Point, (780., 80.), items());
        let (x, y) = line(&b, 0, 3);
        b.over(x, y, 0., &seven);
        assert_eq!(b.levels[1].r.right(), 780. + 5. - 2.);
    }

    #[test]
    fn new_lines_keep_the_marked_one_and_what_is_open() {
        let mut b = board(Anchor::Bar, (100., 36.), items());
        for k in [DOWN, DOWN, RIGHT, DOWN] { b.key(k, None, &seven); }
        assert_eq!(marked(&b), [Some(3), Some(1)]);
        let mut more = items();
        more.insert(0, Item::new("A new window", 9));
        b.set(more, (100., 36.), true, &seven);
        assert_eq!((marked(&b), b.levels[0].r.x), (vec![Some(4), Some(1)], 100.));
        b.set(vec![Item::new("Open", 1)], (100., 36.), true, &seven);
        assert_eq!(marked(&b), [None]);
    }

    #[test]
    fn dots_are_beside_each_other() {
        let dot = |i| Item::new("", i).checked(false).dot(crate::Colour::WHITE);
        let mut b = board(Anchor::Point, (100., 80.), vec![Item::new("Copy", 1), Item::dots(vec![dot(11), dot(12), dot(13)])]);
        for k in [DOWN, DOWN, RIGHT, RIGHT, RIGHT, LEFT] { b.key(k, None, &seven); }
        assert_eq!((b.levels[0].hot, b.key(ENTER, None, &seven)), (Some((1, 1)), Act::Choose(12)));
        let r = b.levels[0].seen(1);
        assert_eq!(b.click(r.x + 4. + 60., r.y + 13., &seven), Act::Choose(13));
    }
}
