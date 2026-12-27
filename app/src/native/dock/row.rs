//! Draws the row: the plate, the icons with their marks, and the name above one. Everything counts from the corner of the room of the dock.
use vt_draw::{render, Align, Canvas, Colour, Font, Image, R};

use super::{core::{badge, Dock, HOP_MS, PUFF_MS}, geo::{round, TIP}, pics::{Icons, Pic}, plate::Plate};
use crate::native::hud::{asked::Forced, moves::{curve, Move, EASE, USUAL}};

/// The colours of a small capsule with a name: `--name` of dock.css.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Names { pub ground: Colour, pub ink: Colour, pub rim: Colour, pub lit: Colour, pub forced: bool }
impl Names {
    pub fn new(dark: bool, solid: bool, lit: Colour, forced: Option<Forced>) -> Names {
        if let Some(f) = forced { return Names { ground: f.canvas, ink: f.text, rim: f.text, lit: f.highlight, forced: true }; }
        let (ground, ink, rim) = if dark { (Colour::rgb(62, 62, 66).a(0.78), Colour::WHITE, Colour::WHITE.a(0.2)) } else { (Colour::rgb(243, 240, 240).a(0.78), Colour::hex(0x323234), Colour::WHITE.a(0.45)) };
        Names { ground: if solid { Colour::hex(if dark { 0x2c2c2c } else { 0xf7f7f7 }) } else { ground }, ink, rim, lit, forced: false }
    }
    /// `half`: the line inside the edge is half a css px wide.
    pub fn capsule(&self, c: &mut Canvas, r: R, radius: f32, ground: Colour) {
        c.fill(r, radius, ground);
        c.stroke(r, radius, if self.forced { 1. } else { 0.5 }, self.rim);
    }
}
pub const NAME: Font = Font::new(13., 500);

/// The light on the upper and the lower edge of the plate and the thin dark line at its two ends: three pieces, whose middle is as long as needed.
/// middle: where in the height there is something at all, and its colour; one row of pixels each, for a wide picture would be slow to stretch.
pub struct Rim { key: (bool, i64, i64, i64), left: Image, middle: Vec<(f64, Colour)>, right: Image, wide: f64 }
const OUT: i64 = 3;
impl Rim {
    /// dark, height and radius of the plate, scale.
    pub fn new(dark: bool, high: f64, radius: f64, k: f64) -> Rim {
        let (h, r) = (round(high * k) as i64, radius * k);
        let cap = (r.ceil() as i64) + (4. * k).ceil() as i64;
        // How far inside of a box with round corners, its left end only; dy: the box is so much lower.
        let deep = |x: f64, y: f64, dy: f64| {
            let (y, half) = ((y - dy - h as f64 / 2.).abs(), h as f64 / 2.);
            let (px, py) = ((r - x).max(0.), (y - half + r).max(0.));
            if px > 0. && py > 0. { r - px.hypot(py) } else { x.min(half - y) }
        };
        let cover = |d: f64| (d + 0.5).clamp(0., 1.);
        let line = round(1. * k).max(1.).min(round(k).max(1.)) / k * k; // round(1px, one pixel of the screen)
        let (up, low, glow) = if dark { (0.27, 0.27, 0.12) } else { (0.4, 0.56, 0.) };
        let one = |x: i64, y: i64| -> [f64; 2] { // white and black, multiplied, black below
            let (x, y) = (x as f64 + 0.5, y as f64 + 0.5);
            let d = deep(x, y, 0.);
            let there = cover(d);
            let black = 0.24 * cover(deep(x + 1., y, 0.)) * (1. - there);
            let mut white = 0.;
            for a in [glow * 0.5 * erfc(d / (1.25 * k) / std::f64::consts::SQRT_2), low * (1. - cover(deep(x, y, -line))), up * (1. - cover(deep(x, y, line)))] { let a = a * there; white = a + white * (1. - a); }
            [white, black * (1. - white)]
        };
        let piece = |from: i64, to: i64| {
            let mut bits = vec![];
            for y in 0..h { for x in from..to { let [w, b] = one(x, y); let v = (w * 255. + 0.5) as u8; bits.extend_from_slice(&[v, v, v, ((w + b) * 255. + 0.5) as u8]); } }
            Image::from_bgra((to - from) as u32, h as u32, bits)
        };
        let left = piece(-OUT, cap);
        let middle = (0..h).filter_map(|y| { let [w, _] = one(cap, y); (w * 255. >= 0.5).then(|| (y as f64 / k, Colour::WHITE.a(w as f32))) }).collect();
        let n = left.w() as usize;
        let turned = left.bits().chunks_exact(n * 4).flat_map(|row| row.as_chunks::<4>().0.iter().rev().flatten().copied().collect::<Vec<u8>>()).collect();
        Rim { key: Rim::key(dark, high, radius, k), right: Image::from_bgra(n as u32, h as u32, turned), middle, left, wide: n as f64 / k }
    }
    fn key(dark: bool, high: f64, radius: f64, k: f64) -> (bool, i64, i64, i64) { (dark, round(high * k) as i64, round(radius * 100.) as i64, round(k * 100.) as i64) }
    pub fn fits(&self, dark: bool, high: f64, radius: f64, k: f64) -> bool { self.key == Rim::key(dark, high, radius, k) }
    fn draw(&self, c: &mut Canvas, l: f64, r: f64, top: f64, high: f64, k: f64) {
        let out = OUT as f64 / k;
        let (a, b) = (l - out + self.wide, r + out - self.wide);
        c.image(&self.left, at(l - out, top, self.wide, high), 1.);
        if b > a { for (y, white) in &self.middle { c.fill(at(a, top + y, b - a, 1. / k), 0., *white); } }
        c.image(&self.right, at(b, top, self.wide, high), 1.);
    }
}
/// The room for the words in a capsule that was made as wide as they are: on whole pixels it can be a trace narrower, and they must not lose a letter
/// for that. Only one that is as wide as it may be cuts them. seen: how wide it is drawn, most: the widest, air: at both ends together.
pub fn inner(seen: f32, wide: f64, most: f64, air: f32) -> f32 { if wide < most { seen - air + 2. } else { seen - air } }

/// 1 minus the error function: what a soft edge leaves.
fn erfc(x: f64) -> f64 {
    let t = 1. / (1. + 0.3275911 * x.abs());
    let e = t * (0.254829592 + t * (-0.284496736 + t * (1.421413741 + t * (-1.453152027 + t * 1.061405429)))) * (-x * x).exp();
    if x < 0. { 2. - e } else { e }
}
pub fn at(x: f64, y: f64, w: f64, h: f64) -> R { R::new(x as f32, y as f32, w as f32, h as f32) }

/// All that is needed to draw it besides what `Dock` knows. Made outside of `paint`.
pub struct Look {
    pub plate: Plate, pub names: Names, pub forced: Option<Forced>, pub rim: Option<Rim>,
    /// The colour on the glass changes slowly as the glass under it comes and goes.
    pub veil: (Colour, Colour, Move),
    /// How far the dock has slid away (0 to 1).
    pub slide: Move,
    /// The name above an icon: its icon, the words, how wide it is, and how much of it is there.
    pub tip: (String, String, f64), pub tip_seen: Move,
    badges: Vec<(String, u32, Image)>,
}
impl Look {
    pub fn new() -> Look {
        let plate = Plate { dark: true, veil: Colour::CLEAR, solid: false, other: false, muted: false, frosted: false };
        Look { plate, names: Names::new(true, false, Colour::hex(0x306ee2), None), forced: None, rim: None, veil: (Colour::CLEAR, Colour::CLEAR, Move::at(1.)), slide: Move::at(0.), tip: Default::default(), tip_seen: Move::at(0.), badges: vec![] }
    }
    pub fn runs(&self, now: f64) -> bool { self.veil.2.runs(now) || self.slide.runs(now) || self.tip_seen.runs(now) }
    fn veil_now(&self, now: f64) -> Colour { self.veil.0.mix(self.veil.1, self.veil.2.now(now)) }
    /// `slowly`: over 180 ms.
    pub fn dye(&mut self, p: Plate, now: f64, slowly: bool) {
        if p.veil != self.veil.1 {
            let was = self.veil_now(now);
            self.veil = (was, p.veil, Move::at(0.));
            self.veil.2.go(1., now, if slowly { 180. } else { 0. }, crate::native::hud::moves::EVEN);
        }
        self.plate = p;
    }
    /// What has to be drawn outside of `paint`.
    pub fn prepare(&mut self, d: &Dock, now: f64) {
        let (g, dark) = (&d.g, self.plate.dark);
        if g.w <= 0. { return; }
        if !self.rim.as_ref().is_some_and(|r| r.fits(dark, g.plate, g.round, g.k)) { self.rim = Some(Rim::new(dark, g.plate, g.round, g.k)); }
        let still = d.set.still;
        let ms = |v: f64| if still { 1. } else { v };
        match &d.tip {
            Some((id, text)) => {
                if self.tip.1 != *text { let mut w = 0.; render(1., 1., g.k as f32, |c| w = c.measure(text, &NAME)); self.tip.2 = (w as f64 + 22.).min(320.); }
                (self.tip.0, self.tip.1) = (id.clone(), text.clone());
                self.tip_seen.go(1., now, ms(90.), USUAL);
            }
            None => self.tip_seen.go(0., now, ms(90.), USUAL),
        }
        // Badges are drawn large once and made smaller while they grow; at rest they are drawn as they are.
        let u = (g.big / g.s) as f32;
        let side = (u * 1000.) as u32;
        let all: Vec<String> = d.items.iter().filter(|i| i.unread > 0).map(|i| badge(i.unread)).collect();
        self.badges.retain(|b| b.1 == side && all.contains(&b.0));
        for t in all { if d.grows() && !self.badges.iter().any(|b| b.0 == t) { let i = render(48. * u, 28. * u, g.k as f32, |c| draw_badge(c, &t, 44. * u, 4. * u, u)); self.badges.push((t, side, i)); } }
    }
}
/// right, top: of the capsule; u: css px of it.
fn draw_badge(c: &mut Canvas, t: &str, right: f32, top: f32, u: f32) {
    let f = Font::new(12. * u, 600).tabular();
    let w = (c.measure(t, &f) + 10. * u).max(20. * u);
    let r = R::new(right - w, top, w, 20. * u);
    c.shadow(r, 10. * u, 3. * u, u, Colour::BLACK.a(0.3));
    c.fill(r, 10. * u, Colour::hex(0xe8222a));
    c.text(t, &f, r, Colour::WHITE, Align::Centre);
}

/// What the mouse finds at an icon that is drawn, for the comparison with the page: the tile.
pub fn tile(d: &Dock, id: &str) -> Option<R> {
    let (g, i) = (&d.g, d.item(id)?);
    let x = i.x.unwrap_or(i.tx);
    let held = d.drag.as_ref().is_some_and(|h| h.id == id);
    let (s, x) = if held { (1., x) } else { (d.wave.scale(g, x), d.wave.shift(g, x)) };
    Some(at(x - s * g.s / 2., g.top + i.y + g.s - s * g.s, s * g.s, s * g.s))
}

pub fn paint(c: &mut Canvas, d: &Dock, icons: &mut Icons, l: &Look, now: f64) {
    let g = &d.g;
    if g.w <= 0. || !d.ready { return; }
    let k = g.k;
    let down = l.slide.now(now) as f64 * (g.plate + super::geo::SINKS);
    if l.slide.goal() == 1. && !l.slide.runs(now) { return; }
    c.save();
    c.translate(0., down as f32);
    let (left, right) = d.plate();
    let top = g.plate_top();
    let plate = at(left, top, right - left, g.plate);
    // Where the mouse is taken there has to be something: so little that nobody sees it.
    if !d.away {
        let mut put = |x: f64, y: f64, x1: f64, y1: f64| if x1 > x && y1 > y { c.fill(at(x, y, x1 - x, y1 - y), 0., Colour::BLACK.a(0.004)) };
        let (h, low) = (d.hot_now(), top + g.plate);
        let end = h.x + h.w;
        // Around the plate, which is something itself but for its corners.
        put(h.x, h.y, end, top); put(h.x, low, end, g.h);
        put(h.x, top, (left + g.round).min(end), low); put((right - g.round).max(left + g.round), top, end, low);
        if let Some(w) = d.way_up() { put(w.x, w.y, w.x + w.w, top.min(h.y)); }
    }
    let radius = g.round as f32;
    if let Some(f) = &l.forced {
        c.fill(plate, radius, f.canvas); c.stroke(plate, radius, 1., f.text);
    } else if l.plate.solid {
        let dark = l.plate.dark;
        c.shadow(plate, radius, 14., 3., Colour::BLACK.a(0.1));
        c.stroke_out(plate, radius, 0.5, Colour::BLACK.a(0.2));
        c.fill(plate, radius, l.veil_now(now));
        c.stroke(plate, radius, 1., if dark { Colour::WHITE.a(0.14) } else { Colour::BLACK.a(0.1) });
    } else {
        c.fill(plate, radius, l.veil_now(now));
        if let Some(r) = &l.rim { r.draw(c, left, right, top, g.plate, k); }
    }
    if let Some(x) = d.cut {
        let x = g.snap(d.wave.shift(g, x));
        c.fill(c.snap(at(x, g.h - g.edge - g.plate * 0.14 - g.plate * 0.72, 1., g.plate * 0.72)), 0., l.forced.map_or(l.plate.cut(), |f| f.text));
    }
    let held = d.drag.as_ref().map(|h| h.id.as_str());
    for i in d.items.iter().filter(|i| held != Some(&i.e.id)) { item(c, d, icons, l, &i.e.id, now); }
    if let Some((x, y, since)) = d.puff { puff(c, x, y, g.s, ((now - since) / PUFF_MS).clamp(0., 1.) as f32); }
    c.restore();
    // The one that is held lies over all, and does not go down with the others.
    if let Some(id) = held { item(c, d, icons, l, id, now); }
    tip(c, d, l, now);
}

fn item(c: &mut Canvas, d: &Dock, icons: &mut Icons, l: &Look, id: &str, now: f64) {
    let (g, k) = (&d.g, d.g.k);
    let Some(i) = d.item(id) else { return };
    let Some(t) = tile(d, id) else { return };
    let held = d.drag.as_ref().is_some_and(|h| h.id == id);
    let scale = t.w as f64 / g.s;
    let still = scale == 1. || (scale - 1.).abs() < 1e-7;
    let mid = t.x as f64 + t.w as f64 / 2.;
    // As large as at rest: the small picture, on whole pixels of the screen once it has arrived.
    let stands = still && i.x == Some(i.tx) && i.y == i.ty;
    let (x, y) = (mid - g.s / 2., g.top + i.y);
    let (x, y) = if stands || held { (g.snap(x), g.snap(y)) } else { (x, y) };
    let reach = at(x - g.big, y - g.big - 30., g.big * 3., g.big * 2. + 80.);
    if !c.sees(reach) { return; }

    // ---------- the mark under it
    let seen = i.pulse.map_or(i.dot.now(now) as f64, |from| { let t = ((now - from) / (2. * HOP_MS)).fract(); curve([0.42, 0., 0.58, 1.], if t < 0.5 { t * 2. } else { 2. - t * 2. } as f32) as f64 });
    if seen > 0. && !held {
        let dot = g.snap(g.low * 0.262).max(3.);
        let (cx, cy) = (x + g.s / 2., y + g.s + g.low - 1.5 * dot);
        let r = at(cx - dot / 2., cy - dot / 2., dot, dot);
        let r = if stands { c.snap(r) } else { r };
        c.save();
        c.opacity(seen as f32);
        if let (Some(ring), None) = (l.plate.ring(), &l.forced) { c.stroke_out(r, dot as f32 / 2., 0.5, ring); }
        c.fill(r, dot as f32 / 2., l.forced.map_or(l.plate.dot(), |f| f.text));
        c.restore();
    }

    // ---------- the icon
    let em = g.s * scale;
    let hop = i.hop.map_or(0., |h| h.at(now));
    let born = i.born.map_or(1., |b| curve(EASE, ((now - b) / 260.) as f32));
    let low = y + g.s - hop;
    c.save();
    if born < 1. { c.opacity(born); c.zoom(0.3 + 0.7 * born, mid as f32, low as f32); }
    let dim = d.press.as_ref().is_some_and(|p| p.id == id) || d.dropping.as_ref().is_some_and(|p| p.as_deref() == Some(id));
    let shut = icons.shutters.get(id).filter(|_| i.unfolded).map(|s| s.1.clone());
    let pic = if let Some(s) = shut { Some(s) } else if dim { icons.dark(id) } else { icons.pic(id) };
    if let Some(p) = pic {
        let (picture, r) = spot(&p, x, low, em, still, g.s, hop != 0.);
        if held { c.image_shadow(picture, r, 0.14 * em as f32, 0.1 * em as f32, Colour::BLACK.a(0.35)); }
        c.image(picture, r, 1.);
    }
    if i.unread > 0 && !i.unfolded {
        let u = (em / g.s) as f32;
        let (right, top) = ((mid + em / 2.) as f32 + 5. * u, (low - em) as f32 - 5. * u);
        let text = badge(i.unread);
        match l.badges.iter().find(|b| b.0 == text).filter(|_| !still) {
            Some((_, _, p)) => c.image(p, R::new(right - 44. * u, top - 4. * u, p.w() as f32 / k as f32 * u / (g.big / g.s) as f32, p.h() as f32 / k as f32 * u / (g.big / g.s) as f32), 1.),
            None => draw_badge(c, &text, right, top, u),
        }
    }
    c.restore();
}
/// The picture for this size, and where it lies. x: the left edge of the tile at rest, low: the lower edge.
fn spot(p: &Pic, x: f64, low: f64, em: f64, still: bool, s: f64, moves: bool) -> (&Image, R) {
    if still && !moves { return (&p.rest, at(x + p.at.0, low - s + p.at.1, p.w, p.w)); }
    let (w, left) = (p.k * em, x + s / 2. - em / 2.);
    let r = at(left + ((1. - p.k) / 2. + p.dx) * em, low - em + ((1. - p.k) / 2. + p.dy) * em, w, w);
    (if still { &p.rest } else { p.grown.as_ref().unwrap_or(&p.rest) }, r)
}

/// Where something was thrown away: a few round clouds that grow and go.
fn puff(c: &mut Canvas, x: f64, y: f64, s: f64, t: f32) {
    let t = curve([0., 0., 0.58, 1.], t);
    for i in 0..7 {
        let (a, d) = (i as f32 / 6. * std::f32::consts::TAU, if i > 0 { s as f32 * 0.24 } else { 0. });
        let (from, to, k) = if t < 0.35 { ([0.4, 0.5, 0.95], [1.1, 1.1, 0.8], t / 0.35) } else { ([1.1, 1.1, 0.8], [1.9, 0.55, 0.], (t - 0.35) / 0.65) };
        let v = |i: usize| from[i] + (to[i] - from[i]) * k;
        let (cx, cy, r) = (x as f32 + a.cos() * d * v(0), y as f32 + a.sin() * d * v(0) * 0.8, 11. * v(1));
        c.save();
        c.opacity(v(2));
        // `circle at 40% 35%`: as large as the farthest corner is away.
        let far = ((1.2f32).powi(2) + (1.3f32).powi(2)).sqrt() * r;
        c.glow(R::new(cx - r, cy - r, 2. * r, 2. * r), r, cx - 0.2 * r, cy - 0.3 * r, far, far, &[(0., Colour::WHITE), (0.6, Colour::rgb(226, 228, 234).a(0.9)), (1., Colour::rgb(200, 203, 212).a(0.5))]);
        c.restore();
    }
}

fn tip(c: &mut Canvas, d: &Dock, l: &Look, now: f64) {
    let seen = l.tip_seen.now(now);
    let (id, text, wide) = &l.tip;
    if seen <= 0. || text.is_empty() { return; }
    // The page counts with whole css px here.
    let Some((x, low)) = d.tip_at(id, round(*wide)) else { return };
    let r = at(d.g.snap(x - round(*wide) / 2.), d.g.snap(low) - TIP, *wide, TIP);
    let r = c.snap(r);
    c.save();
    c.opacity(seen);
    if !l.names.forced {
        c.shadow(r, 12., 8., 2., Colour::BLACK.a(0.14));
        c.stroke_out(r, 12., 0.5, Colour::BLACK.a(0.12));
    }
    l.names.capsule(c, r, 12., l.names.ground);
    c.text(text, &NAME, R::new(r.x + 11., r.y + 4., inner(r.w, *wide, 320., 22.), 16.), l.names.ink, Align::Left);
    c.restore();
}

/// What a picture covers: the row with every icon as large as it can be and the name above one; and what flies above it.
pub fn parts(d: &Dock, l: &Look, high: f64) -> Vec<R> {
    let g = &d.g;
    let more = 0.3 * 3. * g.pitch + 40.;
    let mut r = at(g.tl.min(d.l) - more, g.h - high, g.tr.max(d.r) - g.tl.min(d.l) + 2. * more, high);
    if let Some((x, _)) = d.tip_at(&l.tip.0, l.tip.2) { r = r.with(&at(x - l.tip.2 / 2. - 12., g.h - high, l.tip.2 + 24., high)); }
    if let Some(w) = d.way_up() { r = r.with(&at(w.x, g.h - high, w.w, high)); }
    let mut out = vec![r];
    // One that is held with its name, and one on its way back: from where it is to its place.
    for i in d.items.iter().filter(|i| i.y < 0. || d.drag.as_ref().is_some_and(|h| h.id == i.e.id)) {
        let (x, held) = (i.x.unwrap_or(i.tx), d.drag.is_some());
        let here = at(x - 90., g.top + i.y - 50., 180., g.s + 80.);
        out.push(if held { here } else { here.with(&at(i.tx - 90., g.top - 50., 180., g.s + 80.)) });
    }
    if let Some((x, y, _)) = d.puff { out.push(at(x - 60., y - 60., 120., 120.)); }
    out
}
