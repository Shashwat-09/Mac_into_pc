//! The window of a menu: how it looks, and what wakes it.
use super::board::{font, head_font, sizes, Act, Board};
use super::watch::Watch;
use super::{glass, Anchor, Bar, Item, Kind, Style, DOUBLE, NEXT, PREVIOUS, RIGHT};
use crate::names::{number_of, Event, Name, Role};
use crate::window::{now, scale_at};
use crate::{text, Align, Canvas, Colour, Face, Font, Image, Input, Sheet, R};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};

/// A menu goes by fading.
const FADE: f64 = 110.;
/// So long a first click on a line with `clicks` waits for a second one.
const TWICE: f64 = 250.;
/// Holding the button that opened the menu for longer than this, or moving it, means: choose by letting go.
const HELD: f64 = 350.;

pub type Done = Box<dyn FnOnce(Option<u32>) + Send>;
/// Tells the end once, whatever happens to the menu.
pub struct Tell(Option<Done>);
impl Tell {
    pub fn new(d: Done) -> Tell { Tell(Some(d)) }
    fn say(&mut self, v: Option<u32>) { if let Some(d) = self.0.take() { d(v); } }
}
impl Drop for Tell { fn drop(&mut self) { self.say(None); } }

pub enum Msg {
    Key { vk: u16, letter: Option<char> },
    /// A press beside the menu, or another program came to the front.
    Elsewhere,
    /// The button that opened the menu is still held: the mouse is there (pixels of the screen), and there it was let go.
    Over(i32, i32), Let(i32, i32),
    Set(Vec<Item>), Tick, Once(u32, u32), Close, Named(String),
    /// It is on the screen.
    There,
    /// The fade is over, whether it could be drawn or not.
    Gone,
}

/// The colours of the theme (ui/tokens.css).
#[derive(Clone, Copy)]
pub struct Dress { pub dark: bool, pub solid: bool, ink: Colour, quiet: Colour, off: Colour, stroke: Colour, sheen: Colour, ground: Colour, ground2: Colour, danger: Colour, lit: Colour }
impl Dress {
    pub fn new(s: &Style) -> Dress {
        let (ink, k) = (if s.dark { Colour::WHITE } else { Colour::hex(0x15141a) }, Colour::BLACK);
        let solid = s.solid || s.behind.is_none();
        Dress {
            dark: s.dark, solid, ink, lit: s.accent, off: ink.a(0.5), quiet: ink.a(if s.dark { 0.82 } else { 0.78 }),
            stroke: if s.dark { ink.a(0.14) } else { k.a(0.1) }, sheen: Colour::WHITE.a(if s.dark { 0.16 } else if solid { 0. } else { 0.6 }),
            ground: if s.dark { Colour::hex(0x1e1e1e) } else { Colour::WHITE }, ground2: Colour::hex(if s.dark { 0x2c2c2c } else { 0xf7f7f7 }), danger: Colour::hex(if s.dark { 0xff8f8a } else { 0xb3261e }),
        }
    }
}

/// Signs that the font does not have, as in ui/panel/menu.js and ui/finder/folders.js: how large, and their lines.
pub fn lines_of(name: &str) -> Option<(f32, f32, &'static str)> {
    Some(match name {
        "laptop" => (18., 16., "M4.6 3.4h8.8a1.2 1.2 0 0 1 1.2 1.2v6.6H3.4V4.6a1.2 1.2 0 0 1 1.2-1.2ZM1.4 13h15.2"),
        "cog" => (18., 16., "M9 3.6a4.4 4.4 0 1 0 0 8.8A4.4 4.4 0 0 0 9 3.6ZM9 6.8a1.2 1.2 0 1 0 0 2.4 1.2 1.2 0 0 0 0-2.4ZM10.2 8h3.2M8.4 7 6.8 4.2M8.4 9l-1.6 2.8M9 2.1v.7M9 13.2v.7M3.1 8h.7M14.2 8h.7M4.8 3.8l.5.5M12.7 11.7l.5.5M4.8 12.2l.5-.5M12.7 4.3l.5-.5"),
        "house" => (18., 16., "M2.6 8.2 9 2.6l6.4 5.6M4.5 6.9v6.5h9V6.9M7.5 13.4V9.5h3v3.9"),
        "people" => (18., 16., "M6 3.6a1.9 1.9 0 1 0 0 3.8 1.9 1.9 0 0 0 0-3.8ZM12.4 3.6a1.9 1.9 0 1 0 0 3.8 1.9 1.9 0 0 0 0-3.8ZM1.8 12.6c.2-2.2 1.8-3.4 4.2-3.4s4 1.2 4.2 3.4ZM12.2 9.2c2.3 0 3.8 1.2 4 3.4h-3.6"),
        "tag" => (16., 16., "M9.1 2h3.6a1.3 1.3 0 0 1 1.3 1.3v3.6a1.9 1.9 0 0 1-.55 1.35l-5.2 5.2a1.6 1.6 0 0 1-2.26 0L2.55 10a1.6 1.6 0 0 1 0-2.26l5.2-5.2A1.9 1.9 0 0 1 9.1 2zM10.8 4.7a.5 .5 0 1 0 1 0a.5 .5 0 1 0-1 0"),
        _ => return None,
    })
}

/// Draws one box. `c` counts from the corner of the screen. `pane`: its glass.
pub fn paint_level(c: &mut Canvas, b: &Board, n: usize, d: &Dress, pane: Option<&glass::Pane>, screen: R, behind: Option<&Image>) {
    let (l, look, k) = (&b.levels[n], b.look, Colour::BLACK);
    let r = l.r;
    const ROUND: f32 = 12.;
    c.save();
    c.crisp(true);
    if look == Anchor::Bar && b.levels[0].items.iter().any(|i| matches!(i.kind, Kind::Sub(_))) {
        c.shadow_spread(r, ROUND, 14., 4., -2., k.a(if d.dark { 0.26 } else { 0.16 }));
    } else {
        c.shadow(r, ROUND, 6., 1., k.a(if d.dark { 0.2 } else { 0.1 }));
        c.shadow_spread(r, ROUND, 30., 10., -4., k.a(if d.dark { 0.42 } else { 0.26 }));
    }
    if look == Anchor::Point {
        c.stroke_out(r, ROUND, 0.5, k.a(0.22));
        match behind.filter(|_| !d.solid) {
            Some(i) => { c.image_window(i, screen, r, ROUND, 1.); c.fill(r, ROUND, d.ground2.a(0.7)); }
            None => c.fill(r, ROUND, d.ground2),
        }
        c.stroke(r, ROUND, 0.5, d.sheen);
    } else if let Some(p) = pane { c.stamp(&p.i, p.x, p.y); } else {
        c.fill(r, ROUND, d.ground);
        c.stroke(r, ROUND, 1., d.stroke);
    }
    if l.scrolls() { c.clip(r, ROUND); }
    for i in 0..l.items.len() { if c.sees(l.seen(i)) { paint_line(c, b, n, i, d); } }
    if l.scrolls() && b.at == n && !b.by_keys {
        let long = (r.h * r.h / l.tall).max(28.);
        c.fill(R::new(r.right() - 7., r.y + 2. + (r.h - long) * l.scroll / (l.tall - r.h), 5., long - 4.), 2.5, d.ink.a(0.34));
    }
    c.restore();
}

fn paint_line(c: &mut Canvas, b: &Board, n: usize, i: usize, d: &Dress) {
    let (l, look) = (&b.levels[n], b.look);
    let (it, r, s, f) = (&l.items[i], l.seen(i), sizes(look), font(look, d.dark));
    match &it.kind {
        Kind::Line => return c.fill(R::new(r.x + s.rule.1, r.y + s.rule.0, r.w - 2. * s.rule.1, 1.), 0., if look == Anchor::Dock { d.stroke } else { d.ink.a(0.13) }),
        Kind::Head => {
            let (x, y) = if look == Anchor::Dock { (24., 5.) } else { (10., 4.) };
            c.text(&it.text, &head_font(look), R::new(r.x + x, r.y + y, r.w - x - 9., 14.), d.quiet, Align::Left);
            return;
        }
        Kind::Dots(all) => {
            for (n, t) in all.iter().enumerate() {
                let (x, y, tone) = (r.x + 4. + n as f32 * 24., r.y + 1., t.dot.unwrap_or(Colour::hex(0x98989d)));
                if l.hot == Some((i, n)) { let o = R::new(x + 5., y + 5., 14., 14.); c.stroke_out(o.inset(-2.), 9., 1.5, tone); c.stroke_out(o, 7., 2., d.ground2); }
                c.circle(x + 12., y + 12., 7., tone);
                // A tick of two lines, as the css turns two edges of a box.
                if t.checked == Some(true) { c.svg_line("M7.8 11.9 10.4 14.4 16 8.8", 24., 24., R::new(x, y - 0.6, 24., 24.), 1.6, Colour::WHITE); }
            }
            return;
        }
        _ => {}
    }
    // The line whose second menu is open stays marked; in the menu bar in grey while mouse and keys are elsewhere.
    let open = b.levels.get(n + 1).is_some_and(|s| s.from == i);
    let hot = l.hot.is_some_and(|h| h.0 == i) && it.enabled;
    let lit = if look == Anchor::Bar { hot && (!open || b.at == n) } else { hot || open };
    if lit || open { c.fill(r, 7., if lit { d.lit } else { d.ink.a(0.11) }); }
    let ink = if lit { Colour::WHITE } else if !it.enabled { d.off } else if it.danger { d.danger } else { d.ink };
    let end = if lit { Colour::WHITE } else if !it.enabled { d.off } else { d.ink.a(if d.dark { 0.901 } else { 0.879 }) };
    let my = r.y + 12.;
    if it.checked == Some(true) {
        let (x, bold) = match look { Anchor::Bar => (13. + SET, 0.5), Anchor::Dock => (14., 0.), Anchor::Point => (13., 0.) };
        c.sign(crate::glyph("check"), 11., r.x + x, my, bold, ink);
    } else if it.low { diamond(c, r.x + 14., my, ink); }
    let label = b.label(it, l.ticks);
    let x = r.x + label - b.sign_room(it);
    if let Some(p) = &it.picture {
        // As large as it fits into 18 x 18.
        let k = 18. / p.w().max(p.h()).max(1) as f32;
        let (w, h) = (p.w() as f32 * k, p.h() as f32 * k);
        c.image(p, R::new(x + 9. - w / 2., my - h / 2., w, h), 1.);
    } else if let Some(t) = it.dot { c.circle(x + 6., my, 6., t); } else if it.has_sign() { sign(c, b, it, x, my, ink); }
    // What stands at the right.
    let right = r.right() - s.right;
    let mut room = right - (r.x + label);
    if matches!(it.kind, Kind::Sub(_)) {
        // In the menu bar and the dock the arrow stands on the line of the letters, on the desktop in the middle.
        let (size, ink, bold) = if look == Anchor::Bar { (11., if it.enabled && !lit { d.ink } else { end }, 0.4) } else { (s.arrow, end, 0.) };
        let x = right - s.arrow + size / 2.;
        if look == Anchor::Point { c.sign(crate::glyph("right"), size, x, my, bold, ink); } else { c.sign_on(crate::glyph("right"), size, x, r.y + 4. + c.stand(&f, 16.), bold, ink); }
        room -= s.keys + s.arrow;
    } else if !it.keys.is_empty() {
        room -= s.keys + c.text(&it.keys, &f, R::new(r.x, r.y + 4., right - r.x, 16.), end, Align::Right);
    }
    c.text(&it.text, &f, R::new(r.x + label, r.y + 4., room.max(0.) + 0.05, 16.), ink, Align::Left);
}
/// The narrow spacing of the menus in the menu bar also counts behind a sign: in the middle of its place it stands so far to the right.
const SET: f32 = 0.13;
/// A square of 6 px on its corner, a little round.
fn diamond(c: &mut Canvas, x: f32, y: f32, ink: Colour) {
    c.crisp(false);
    c.svg("M8.536 4.293A1 1 0 0 1 8.536 5.707L5.707 8.536A1 1 0 0 1 4.293 8.536L1.464 5.707A1 1 0 0 1 1.464 4.293L4.293 1.464A1 1 0 0 1 5.707 1.464Z", 10., 10., R::new(x - 5., y - 5., 10., 10.), ink);
    c.crisp(true);
}

fn sign(c: &mut Canvas, b: &Board, it: &Item, x: f32, my: f32, ink: Colour) {
    if let Some((w, h, path)) = lines_of(it.symbol) {
        let x = if b.slim() { x - 3.5 } else { x };
        c.svg_line(path, w, h, R::new(x, my - h / 2., w, h), 1.25, ink);
    } else if let Some(wins) = it.symbol.strip_prefix("screen:") {
        let o = R::new(if b.slim() { x - 3.5 } else { x }, my - 8., 18., 16.);
        c.save();
        c.crisp(false);
        c.stroke(R::new(o.x + 0.975, o.y + 1.275, 16.05, 13.45), 3.025, 1.25, ink);
        for w in wins.split(';') {
            let v: Vec<f32> = w.split(',').filter_map(|v| v.trim().parse().ok()).collect();
            if let [wx, wy, ww, wh] = v[..] { c.fill(R::new(o.x + 3.7 + 0.106 * wx, o.y + 4. + 0.08 * wy, 0.106 * ww, 0.08 * wh), 0.8, ink); }
        }
        c.restore();
    } else {
        let size = sizes(b.look).sign;
        let wide = if b.look == Anchor::Point { size } else { 18. };
        c.symbol(it.symbol, size, x + wide / 2. + if b.look == Anchor::Bar { SET } else { 0. }, my, ink);
    }
}

/// Draws a menu as it would stand on a screen of that size, for `super::picture`.
#[allow(clippy::too_many_arguments)]
pub fn paint_all(c: &mut Canvas, screen: (f32, f32), at: (f32, f32), look: Anchor, items: Vec<Item>, style: &Style, bar: Bar, keys: &[u16]) {
    let (k, d, whole) = (c.scale(), Dress::new(style), R::new(0., 0., screen.0, screen.1));
    let measure = |s: &str, f: &Font| text::wide(s, f, k);
    let mut b = Board::new(items, look, at, whole, d.dark, bar.wide, bar.slim, &measure);
    for v in keys { b.key(*v, None, &measure); }
    let behind = style.behind.as_ref().filter(|_| !d.solid);
    for n in 0..b.levels.len() {
        let pane = behind.filter(|_| look != Anchor::Point).map(|i| glass::pane(&glass::Behind { i, screen }, b.levels[n].r, b.levels[0].r, b.plate, 12., k, d.dark, glass::amount()));
        paint_level(c, &b, n, &d, pane.as_ref(), whole, behind);
    }
}

// ---------- the window ----------

pub struct Shown {
    me: Sheet<Msg>, board: Board, at: (f32, f32), dress: Dress, behind: Option<Image>, tell: Tell, open: Arc<AtomicBool>, watch: Option<Watch>,
    k: f32,
    /// The screen in pixels, and this window in it.
    screen: (i32, i32, i32, i32), place: (i32, i32, i32, i32),
    /// The glass of each box, with the place for which it was made.
    glass: Vec<(R, glass::Pane)>,
    since: f64, from: Option<(i32, i32)>, moved: bool, pressed: bool, once: u32, twice: bool, fading: Option<f64>, tick: f64, name: String,
}
impl Shown {
    #[allow(clippy::too_many_arguments)]
    pub fn new(me: &Sheet<Msg>, at: (i32, i32), look: Anchor, items: Vec<Item>, style: Style, bar: Bar, tell: Tell, open: Arc<AtomicBool>, unseen: bool) -> Shown {
        let k = scale_at((at.0, at.1, 1, 1));
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe { let _ = GetMonitorInfoW(MonitorFromPoint(POINT { x: at.0, y: at.1 }, MONITOR_DEFAULTTONEAREST), &mut m); }
        let r = m.rcMonitor;
        let screen = (r.left, r.top, (r.right - r.left).max(1), (r.bottom - r.top).max(1));
        let css = ((at.0 - screen.0) as f32 / k, (at.1 - screen.1) as f32 / k);
        let dress = Dress::new(&style);
        let board = Board::new(items, look, css, R::new(0., 0., screen.2 as f32 / k, screen.3 as f32 / k), dress.dark, bar.wide, bar.slim, &|s, f| text::wide(s, f, k));
        let mut s = Shown {
            me: me.clone(), board, at: css, dress, behind: style.behind.filter(|b| !dress.solid && b.w() > 1 && b.h() > 1), tell, open, watch: None, k, screen, place: (0, 0, 0, 0), glass: vec![],
            since: now(), from: None, moved: false, pressed: false, once: 0, twice: false, fading: None, tick: 0., name: String::new(),
        };
        s.fit();
        if !unseen { s.watch = Watch::start(me.clone(), s.place_of_boxes()); }
        s
    }
    fn act(&mut self, f: impl FnOnce(&mut Board, &dyn Fn(&str, &Font) -> f32) -> Act) {
        let k = self.k;
        let marks = |b: &Board| b.levels.iter().map(|l| (l.hot, l.scroll)).collect::<Vec<_>>();
        let (was, at, here) = (marks(&self.board), self.board.at, self.here_now());
        let act = f(&mut self.board, &|s, f| text::wide(s, f, k));
        // The keys are on another line now.
        if let Some(id) = self.here_now().filter(|_| act != Act::Close).filter(|i| here != Some(*i)) { self.me.tell_reader(Event::Here(id)); }
        if let Some(t) = self.board.waits().filter(|t| *t != self.tick) { self.tick = t; self.me.after((t - now()).max(0.) + 1., Msg::Tick); }
        match act {
            Act::Boxes => { self.fit(); if let Some(w) = &self.watch { w.boxes(self.place_of_boxes()); } }
            Act::Choose(id) => self.end(Some(id)),
            Act::Close => self.end(None),
            Act::Turn(right) => if self.board.look == Anchor::Bar { self.end(Some(if right { NEXT } else { PREVIOUS })); },
            Act::None | Act::Redraw => {
                let moved = at != self.board.at;
                for (n, (l, w)) in self.board.levels.iter().zip(&was).enumerate() {
                    if l.scroll != w.1 || (moved && l.scrolls()) { self.me.redraw_part(self.here(l.r)); continue; }
                    let open = self.board.levels.get(n + 1).filter(|_| moved).map(|s| (s.from, 0));
                    let marks = if l.hot != w.0 { [l.hot, w.0] } else { [None, None] };
                    for h in marks.into_iter().chain([open]).flatten() { self.me.redraw_part(self.here(l.seen(h.0))); }
                }
            }
        }
    }
    /// From css px of the screen to css px of the window.
    fn here(&self, r: R) -> R { r.moved((self.screen.0 - self.place.0) as f32 / self.k, (self.screen.1 - self.place.1) as f32 / self.k) }
    fn there(&self, x: f32, y: f32) -> (f32, f32) { (x + (self.place.0 - self.screen.0) as f32 / self.k, y + (self.place.1 - self.screen.1) as f32 / self.k) }
    fn place_of_boxes(&self) -> Vec<(i32, i32, i32, i32)> {
        let (k, s) = (self.k, self.screen);
        self.board.levels.iter().map(|l| (s.0 + (l.r.x * k) as i32, s.1 + (l.r.y * k) as i32, s.0 + (l.r.right() * k) as i32 + 1, s.1 + (l.r.bottom() * k) as i32 + 1)).collect()
    }
    /// The window around all boxes and their shadows. One in the menu bar leaves the bar free.
    fn fit(&mut self) {
        let all = self.board.levels.iter().map(|l| l.r).reduce(|a, b| a.with(&b)).unwrap_or_default();
        let top = if self.board.look == Anchor::Bar { 6. } else { 34. };
        let px = |v: f32| (v * self.k).round() as i32;
        let (x, y) = (self.screen.0 + px(all.x - 44.), self.screen.1 + px(all.y - top));
        self.place = (x, y, px(all.w + 88.), px(all.h + top + 56.));
        self.me.place(self.place.0, self.place.1, self.place.2, self.place.3);
        self.me.redraw();
    }
    fn end(&mut self, v: Option<u32>) {
        if self.fading.is_some() { return; }
        self.open.store(false, SeqCst);
        self.watch = None;
        self.me.tell_reader(Event::Closed);
        self.tell.say(v);
        // The one beside it stands there at once.
        if matches!(v, Some(NEXT | PREVIOUS)) { self.fading = Some(f64::MIN); self.me.close(); return; }
        self.fading = Some(now());
        self.me.after(FADE + 60., Msg::Gone);
        self.me.redraw_part(R::new(0., 0., 1., 1.));
    }
    /// The number of a line for a screen reader; `dot`: of one of the dots in it, 0 is the line itself.
    fn number(&self, lv: usize, i: usize, dot: usize) -> u64 { let l = &self.board.levels[lv].items[i]; number_of((lv, i, l.id, &l.text, dot)) }
    fn here_now(&self) -> Option<u64> {
        if !self.board.by_keys { return None; }
        let (lv, (i, n)) = self.board.levels.iter().enumerate().rev().find_map(|(lv, l)| Some((lv, l.hot?)))?;
        Some(self.number(lv, i, if matches!(self.board.levels[lv].items[i].kind, Kind::Dots(_)) { n + 1 } else { 0 }))
    }
    fn click(&mut self, x: f32, y: f32) { self.act(|b, m| b.click(x, y, m)); }
}

impl Face for Shown {
    type Msg = Msg;
    fn paint(&mut self, c: &mut Canvas, t: f64) -> bool {
        if let Some(from) = self.fading {
            let left = 1. - (t - from) / FADE;
            if left <= 0. { self.me.close(); return false; }
            self.me.alpha(left as f32);
        }
        c.shift(self.screen.0 - self.place.0, self.screen.1 - self.place.1);
        let screen = R::new(0., 0., self.screen.2 as f32 / self.k, self.screen.3 as f32 / self.k);
        let glassy = self.board.look != Anchor::Point && self.behind.is_some();
        for n in 0..self.board.levels.len() {
            let r = self.board.levels[n].r;
            if glassy && self.glass.get(n).is_none_or(|g| g.0 != r) {
                if let Some(b) = &self.behind { let p = glass::pane(&glass::Behind { i: b, screen: (screen.w, screen.h) }, r, self.board.levels[0].r, self.board.plate, 12., self.k, self.dress.dark, glass::amount()); self.glass.truncate(n); self.glass.push((r, p)); }
            }
            paint_level(c, &self.board, n, &self.dress, self.glass.get(n).filter(|_| glassy).map(|g| &g.1), screen, self.behind.as_ref());
        }
        self.fading.is_some()
    }
    fn names(&self) -> Vec<Name> {
        let mut out = vec![Name::window(Role::Menu, if self.name.is_empty() { "Menu" } else { &self.name })];
        if self.fading.is_some() { return out; }
        let here = self.here_now();
        for (lv, l) in self.board.levels.iter().enumerate() {
            // A second menu belongs to the line that opened it.
            let of = if lv == 0 { 0 } else {
                let (line, me) = (self.number(lv - 1, l.from, 0), number_of(("second menu", lv, l.from)));
                out.push(Name::new(me, Role::Menu, self.here(l.r), &self.board.levels[lv - 1].items[l.from].text).inside(line));
                me
            };
            for (i, it) in l.items.iter().enumerate() {
                let id = self.number(lv, i, 0);
                // Only what is seen has a place; the rest is there all the same.
                let r = l.seen(i).cut(&l.r);
                let r = if r.h > 0. { self.here(r) } else { r };
                // Without the signs that only keep a letter from choosing.
                let text = if it.said.is_empty() { it.text.trim_start_matches('\u{2060}') } else { &it.said };
                let n = |role| Name::new(id, role, r, text).inside(of);
                match &it.kind {
                    Kind::Line => out.push(n(Role::Rule)),
                    Kind::Head => out.push(n(Role::Text)),
                    Kind::Dots(all) => {
                        out.push(Name { text: if text.is_empty() { "Tags" } else { text }.into(), ..n(Role::Group) });
                        for (k, d) in all.iter().enumerate() {
                            let me = self.number(lv, i, k + 1);
                            out.push(Name::new(me, Role::Check, R::new(r.x + 4. + 24. * k as f32, r.y + 1., 24., (r.h - 2.).max(0.)), &d.text).inside(id).on(d.checked == Some(true)).here(here == Some(me)));
                        }
                    }
                    Kind::Item | Kind::Sub(_) => {
                        let mut n = n(Role::Line).off(!it.enabled).keys(&it.keys).here(here == Some(id));
                        n.on = it.checked.filter(|_| it.said.is_empty());
                        if matches!(it.kind, Kind::Sub(_)) { n.open = Some(self.board.levels.get(lv + 1).is_some_and(|s| s.from == i)); }
                        out.push(n);
                    }
                }
            }
        }
        out
    }
    fn act(&mut self, id: u64, a: crate::Act, _: &Sheet<Msg>) -> bool {
        if self.fading.is_some() { return true; }
        let all = self.board.levels.iter().enumerate().flat_map(|(lv, l)| l.items.iter().enumerate().flat_map(move |(i, it)| { let n = if let Kind::Dots(d) = &it.kind { d.len() } else { 0 }; (0..=n).map(move |d| (lv, i, d)) }));
        let Some((lv, i, dot)) = all.into_iter().find(|(lv, i, d)| self.number(*lv, *i, *d) == id) else { return true };
        let it = &self.board.levels[lv].items[i];
        if a == crate::Act::Menu { if it.clicks && it.enabled { let id = it.id; self.end(Some(id | RIGHT)); } return true; }
        self.act(|b, m| b.press(lv, (i, dot.saturating_sub(1)), m));
        true
    }
    fn input(&mut self, i: Input, _: &Sheet<Msg>) {
        if self.fading.is_some() { return; }
        match i {
            Input::Move { x, y } => { let (x, y) = self.there(x, y); self.act(|b, m| b.over(x, y, now(), m)); }
            Input::Leave => self.act(|b, _| b.left()),
            Input::Wheel { x, y, by } => { let (x, y) = self.there(x, y); self.act(|b, _| b.wheel(x, y, by)); }
            Input::Down { double, .. } => { self.pressed = true; self.twice = double; }
            Input::Up { x, y, button } => {
                if !std::mem::take(&mut self.pressed) { return; }
                let (x, y) = self.there(x, y);
                let clicks = self.board.line(x, y).filter(|l| l.clicks && matches!(l.kind, Kind::Item)).map(|l| l.id);
                match (clicks, button) {
                    (Some(id), 2) => self.end(Some(id | RIGHT)),
                    (Some(id), 0) if self.twice => { self.once += 1; self.end(Some(id | DOUBLE)); }
                    (Some(id), 0) => { self.once += 1; self.me.after(TWICE, Msg::Once(id, self.once)); }
                    (None, 0) => self.click(x, y),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    fn told(&mut self, m: Msg, s: &Sheet<Msg>) {
        if let Msg::Close = m { self.open.store(false, SeqCst); self.watch = None; self.fading = Some(f64::MIN); s.close(); self.tell.say(None); return; }
        if let Msg::Gone = m { s.close(); return; }
        if self.fading.is_some() { return; }
        let css = |p: (i32, i32)| ((p.0 - self.screen.0) as f32 / self.k, (p.1 - self.screen.1) as f32 / self.k);
        match m {
            Msg::Key { vk, letter } => { if let Some(w) = &self.watch { w.heard(); } self.act(|b, m| b.key(vk, letter, m)); }
            Msg::Elsewhere => self.end(None),
            Msg::Over(x, y) => {
                let from = *self.from.get_or_insert((x, y));
                self.moved |= (x - from.0).abs().max((y - from.1).abs()) > 4;
                let (x, y) = css((x, y));
                self.act(|b, m| b.over(x, y, now(), m));
            }
            Msg::Let(x, y) => {
                // A short click only opened the menu; one that was held or moved chooses.
                if !self.moved && now() - self.since < HELD { return; }
                let (x, y) = css((x, y));
                // Beside it nothing happens: the menu stays open, as after a click.
                self.click(x, y);
            }
            Msg::Set(items) => { let (at, dark) = (self.at, self.dress.dark); self.act(|b, m| b.set(items, at, dark, m)); }
            Msg::Tick => self.act(|b, m| b.tick(now(), m)),
            Msg::Once(id, n) => if n == self.once { self.end(Some(id)); },
            Msg::Named(n) => self.name = n,
            Msg::There => self.me.tell_reader(Event::Opened),
            Msg::Close | Msg::Gone => {}
        }
    }
}
