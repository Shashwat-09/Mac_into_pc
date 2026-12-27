//! Record Player: the song that is playing as a record, seen from above. Its needle stands as far in as the song is.
use super::{kit::*, soft};
use std::{cell::OnceCell, f32::consts::PI};
use vt_draw::{render, Align, Canvas, Colour, Image, Name, Role, R};

/// How long a pressed button is believed while the player still tells the old state, as in the card Now Playing.
const TRUST: i64 = 4000;
/// 33 1/3 turns in a minute: degrees in a ms.
const SPEED: f64 = 0.2;
/// The arm needs so many ms from its rest to the record.
const SWING: i64 = 700;
const STEPS: f32 = 200.;

// ---------- where things are ----------
/// The middle of the record and how large it is; the pin of the arm and how long that is.
#[derive(Clone, Copy)]
struct Deck { x: f32, y: f32, r: f32, pin: (f32, f32), arm: f32 }
impl Deck {
    fn of(size: &str) -> Deck {
        if size == "m" { Deck { x: 82., y: 82., r: 65., pin: (151., 25.), arm: 86. } } else { Deck { x: 78., y: 86., r: 65., pin: (142., 25.), arm: 83. } }
    }
    fn all(&self) -> R { R::new(self.x - self.r, self.y - self.r, 2. * self.r, 2. * self.r) }
    fn label(&self) -> f32 { self.r * LABEL }
    /// The direction of the arm (0: down, a quarter turn: left) that puts the needle so far from the middle of the record.
    fn turn(&self, far: f32) -> f32 {
        let (dx, dy) = (self.pin.0 - self.x, self.y - self.pin.1);
        let d = dx.hypot(dy);
        dx.atan2(dy) - ((d * d + self.arm * self.arm - far * far) / (2. * d * self.arm)).clamp(-1., 1.).acos()
    }
    /// `part`: how far the song is. None: the arm rests beside the record.
    fn lean(&self, part: Option<f32>) -> f32 { self.turn(match part { Some(k) => self.r * (OUTER + (INNER - OUTER) * k.clamp(0., 1.)), None => self.r + 9. }) }
}
/// In parts of the record: its label, and where the groove begins and ends.
const LABEL: f32 = 0.43;
const OUTER: f32 = 0.95;
const INNER: f32 = 0.49;
/// Room around the picture of the record for its shadow, css px.
const ROOM: f32 = 16.;

// ---------- pictures made once ----------
fn ease(a: f32, b: f32, v: f32) -> f32 { let t = ((v - a) / (b - a)).clamp(0., 1.); t * t * (3. - 2. * t) }
/// Uneven but always the same, 0 to 1.
fn grain(n: u32) -> f32 { let h = (n ^ n >> 15).wrapping_mul(0x2c1b_3c6d); let h = (h ^ h >> 12).wrapping_mul(0x297a_2d39); ((h ^ h >> 15) & 0xffff) as f32 / 65_535. }
/// The vinyl, `n` pixels wide: fine grooves, four quiet bands between the songs, and two wedges of light that lie across it. No colour at all, so it is
/// the same on clear glass.
fn vinyl(n: u32) -> Image {
    let half = n as f32 / 2.;
    // Each groove is about a pixel and a half wide and has a depth of its own.
    let deep = |r: f32| { let v = r * half / 1.5; let (i, k) = (v.floor(), v - v.floor()); let (a, b) = (grain(i as u32 + 11), grain(i as u32 + 12)); a + (b - a) * ease(0., 1., k) };
    let mut bits = Vec::with_capacity((n * n * 4) as usize);
    for j in 0..n { for i in 0..n {
        let (x, y) = ((i as f32 + 0.5 - half) / half, (j as f32 + 0.5 - half) / half);
        let r = x.hypot(y);
        let cover = ((1. - r) * half + 0.5).clamp(0., 1.);
        if cover <= 0. { bits.extend_from_slice(&[0; 4]); continue; }
        // Grooves only between the edge and the label; none where a song ends.
        let mut cut = ease(LABEL + 0.035, LABEL + 0.065, r) * (1. - ease(0.952, 0.972, r));
        for gap in [0.575, 0.68, 0.815] { cut *= 1. - 0.85 * (-((r - gap) * half / 1.1).powi(2)).exp(); }
        let g = deep(r) * cut;
        // The light falls in from the upper left and comes back from the other side.
        let a = y.atan2(x) - 1.13 * PI;
        let (one, two) = (a.cos().abs().powi(22), (a - 0.34).cos().abs().powi(70));
        let shine = (0.2 * one + 0.09 * two) * ease(LABEL, 0.62, r) * (1. - 0.5 * ease(0.86, 1., r));
        let edge = 0.2 * (-((r - 0.982) * half / 0.8).powi(2)).exp() * (0.35 + 0.65 * (0.5 - 0.5 * (y.atan2(x) + 0.75 * PI + PI).cos()));
        let v = 0.062 + 0.045 * g + shine * (0.5 + 0.75 * g) + edge;
        // A little noise, or the soft light would show steps.
        let v = ((v * 255. + grain(j * n + i) - 0.5).clamp(0., 255.) * cover + 0.5) as u8;
        bits.extend_from_slice(&[v, v, v, (cover * 255. + 0.5) as u8]);
    } }
    Image::from_bgra(n, n, bits)
}
/// The record with its shadow, all that stands still.
fn plate(d: &Deck, scale: f32) -> Image {
    let (w, n) = (2. * (d.r + ROOM), (2. * d.r * scale).round() as u32);
    let disc = vinyl(n);
    render(w, w, scale, |c| {
        let r = c.snap(R::new(ROOM, ROOM, 2. * d.r, 2. * d.r));
        c.shadow(r, d.r, 10., 4., BLACK.a(0.32));
        c.shadow(r, d.r, 3., 1., BLACK.a(0.3));
        c.image(&disc, R::new(r.x, r.y, n as f32 / scale, n as f32 / scale), 1.);
    })
}
/// The cover as a round label, with a clear rim so that its edge stays soft while it turns.
fn label(cover: &Image, r: f32, scale: f32) -> Image {
    let w = 2. * r + 4.;
    render(w, w, scale, |c| {
        let (b, iw, ih) = (R::new(2., 2., 2. * r, 2. * r), cover.w().max(1) as f32, cover.h().max(1) as f32);
        let k = (b.w / iw).max(b.h / ih);
        c.image_window(cover, R::new(b.x + (b.w - iw * k) / 2., b.y + (b.h - ih * k) / 2., iw * k, ih * k), b, r, 1.);
        c.stroke(b, r, 0.75, BLACK.a(0.35));
    })
}
fn grey(i: &Image) -> Image {
    let bits = i.bits().as_chunks::<4>().0.iter().flat_map(|p| { let v = (0.0722 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.2126 * p[2] as f32).round() as u8; [v, v, v, p[3]] }).collect();
    Image::from_bgra(i.w(), i.h(), bits)
}
struct Label { of: (u64, u64), own: Image, grey: OnceCell<Image> }

// ---------- the card ----------
#[derive(Default)]
pub struct Record {
    now: Option<Media>,
    /// The place in the song by our own count: seconds, and since when (ms).
    base: f64, since: i64,
    /// Pressed: play or pause, and until when that is believed.
    wish: Option<(bool, i64)>,
    /// How far the record was turned when it began to turn, degrees, and when that was. None: it stands.
    angle: f64, turns: Option<i64>,
    /// When the arm began to swing to the record.
    swing: Option<i64>,
    /// Size and scale of the picture of the record.
    made: u64, plate: Option<Image>, label: Option<Label>,
}
impl Record {
    fn playing(&self) -> bool { self.now.as_ref().is_some_and(|m| self.wish.map_or(m.playing, |w| w.0)) }
    fn long(&self) -> f64 { self.now.as_ref().map_or(0., |m| f64::from(m.long)) }
    fn pos(&self, ms: i64) -> f64 {
        let long = self.long();
        (self.base + if self.playing() { (ms - self.since).max(0) as f64 / 1000. } else { 0. }).min(if long > 0. { long } else { f64::INFINITY })
    }
    fn part(&self, ms: i64) -> f32 { if self.long() > 0. { (self.pos(ms) / self.long()) as f32 } else { 0. } }
    /// So many steps has the arm over the record: between two of them only the disc has to be drawn.
    fn step(&self, ms: i64) -> i64 { (self.part(ms) * STEPS) as i64 }
    /// Until when nothing changes but the disc, unix ms.
    fn still(&self, x: &Ctx) -> Option<i64> {
        let (ms, long, pos) = (x.now.ms, self.long(), self.pos(x.now.ms));
        let mut at: Vec<f64> = vec![];
        if let Some(s) = self.swing.filter(|s| ms - s < SWING) { at.push((s + SWING - ms) as f64); }
        if long > 0. { at.push(((self.step(ms) + 1) as f64 * long / f64::from(STEPS) - pos) * 1000.); if x.size() == "m" { at.push((pos.floor() + 1. - pos) * 1000.); } }
        at.into_iter().reduce(f64::min).map(|n| ms + (n.ceil() as i64).max(10))
    }
    fn turned(&self, ms: i64) -> f64 { (self.angle + self.turns.map_or(0., |t| (ms - t).max(0) as f64 * SPEED)).rem_euclid(360.) }
    fn update(&mut self, m: Option<&Media>, ms: i64) {
        let Some(m) = m else { (self.now, self.wish, self.base) = (None, None, 0.); return };
        let fresh = self.now.as_ref().is_none_or(|n| (&n.title, &n.artist, &n.app) != (&m.title, &m.artist, &m.app));
        let (mine, p) = (if fresh { -1. } else { self.pos(ms) }, f64::from(m.at));
        if self.wish.is_some_and(|w| fresh || m.playing == w.0 || ms > w.1) { self.wish = None; }
        self.now = Some(m.clone());
        // Whole seconds are told: our own count goes on while it agrees, so the needle never jumps back.
        self.base = if mine >= p && mine <= p + 1. { mine } else { p };
        self.since = ms;
    }
    /// The record turns or stands; where it was it stays.
    fn spin(&mut self, on: bool, ms: i64) {
        match (on, self.turns) {
            (true, None) => self.turns = Some(ms),
            (false, Some(_)) => { self.angle = self.turned(ms); self.turns = None; }
            _ => {}
        }
    }
    fn title(m: &Media) -> &str { if !m.title.is_empty() { &m.title } else if !m.app.is_empty() { &m.app } else { "Unknown Title" } }
    /// The arm at this moment.
    fn lean(&self, d: &Deck, ms: i64, calm: bool) -> f32 {
        let rest = d.lean(None);
        if !self.playing() { return rest; }
        let there = d.lean(Some(self.step(ms) as f32 / STEPS));
        let k = match self.swing { Some(s) if !calm => ease(0., 1., (ms - s) as f32 / SWING as f32), _ => 1. };
        rest + (there - rest) * k
    }
}
/// "1:22", and with hours "1:02:03".
fn minutes(s: f64) -> String { let s = s.max(0.) as u64; if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) } }
const LEFT: f32 = 184.;
const WIDE: f32 = 144.;
const LINE: R = R::new(LEFT, 121., WIDE, 3.);

/// The arm from above. All of it is turned around the pin, so it is drawn as places along the arm and beside it.
fn arm(c: &mut Canvas, d: &Deck, turn: f32, l: &Look, all: R) {
    let (s, k) = turn.sin_cos();
    let at = |along: f32, side: f32| (d.pin.0 - along * s + side * k, d.pin.1 + along * k + side * s);
    let path = |p: &[(f32, f32)]| { let q: Vec<_> = p.iter().map(|p| at(p.0, p.1)).collect(); match q[..] { [a, b] => format!("M{:.2} {:.2}L{:.2} {:.2}", a.0, a.1, b.0, b.1), [a, b, m, z] => format!("M{:.2} {:.2}L{:.2} {:.2}Q{:.2} {:.2} {:.2} {:.2}", a.0, a.1, b.0, b.1, m.0, m.1, z.0, z.1), _ => String::new() } };
    let n = d.arm;
    let (tube, head, weight) = (path(&[(0., 0.), (n - 32., 0.), (n - 20., 0.), (n - 12., 3.)]), path(&[(n - 12.5, 2.9), (n - 1.5, -0.3)]), path(&[(-8.5, 0.), (-13., 0.)]));
    let (metal, dim) = (l.g(Colour::hex(0xe9e6e1)), l.g(Colour::hex(0xa9a5a0)));
    let line = |c: &mut Canvas, p: &str, w: f32, k: Colour| c.svg_line(p, all.w, all.h, all, w, k);
    // The base lies on the deck, the arm above it: so its shadow falls a little aside.
    c.circle(d.pin.0, d.pin.1 + 1., 10.5, BLACK.a(0.12));
    c.circle(d.pin.0, d.pin.1, 10., l.plate.mix(l.ink, 0.1).a(1.));
    c.ring(d.pin.0, d.pin.1, 10., 0.75, 0., 1., l.ink.a(0.22));
    c.save();
    c.translate(1.6, 2.6);
    for (w, a) in [(5., 0.07), (3.2, 0.12)] { line(c, &tube, w, BLACK.a(a)); }
    for (w, a) in [(8., 0.07), (6., 0.12)] { line(c, &head, w, BLACK.a(a)); line(c, &weight, w + 1., BLACK.a(a)); }
    c.restore();
    line(c, &path(&[(0., 0.), (-10., 0.)]), 2.6, dim);
    line(c, &weight, 6.5, dim);
    line(c, &tube, 3., dim);
    line(c, &tube, 1.8, metal);
    line(c, &head, 5.4, if l.forced.is_some() { l.ink } else { l.g(l.red) });
    c.circle(d.pin.0, d.pin.1, 5.2, dim);
    c.circle(d.pin.0, d.pin.1, 4.4, metal);
}
impl Card for Record {
    fn hear(&mut self, x: &Ctx) {
        let (ms, was, known) = (x.now.ms, self.playing(), self.now.is_some());
        let m = x.d.status.as_ref().and_then(|s| s.media.as_ref());
        if m != self.now.as_ref() || self.wish.is_some_and(|w| ms > w.1) { self.update(m, ms); }
        let on = self.playing();
        if on != was { self.swing = (on && known).then_some(ms); }
        // Some players still say that they play when the song is over.
        self.spin(on && !x.d.calm && (self.long() <= 0. || self.pos(ms) < self.long()), ms);
        // The pictures: only when the size or the song is another one.
        let (d, made) = (Deck::of(x.size()), hash(&(x.size(), x.scale.to_bits())));
        if self.made != made || self.plate.is_none() { (self.made, self.plate, self.label) = (made, Some(plate(&d, x.scale)), None); }
        let art = self.now.as_ref().and_then(|m| m.art);
        if self.label.as_ref().is_some_and(|l| Some(l.of.0) != art) { self.label = None; }
        if let (None, Some(a)) = (&self.label, art) {
            if let Some(Some(p)) = x.d.pics.get(&Want::Cover(a)) { self.label = Some(Label { of: (a, made), own: label(p.own(), d.label(), x.scale), grey: OnceCell::new() }); }
        }
    }
    fn dress(&self, x: &Ctx, l: &mut Look) { soft::dress(x, l, "rose"); }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) {
        let (ms, d, wide) = (x.now.ms, Deck::of(x.size()), x.size() == "m");
        let (w, h) = super::board::css(x.size());
        let all = R::new(0., 0., w, h);
        let turned = self.turned(ms) as f32;
        if let Some(i) = &self.plate {
            let p = c.snap(R::new(d.x - d.r - ROOM, d.y - d.r - ROOM, 1., 1.));
            c.image(i, R::new(p.x, p.y, i.w() as f32 / c.scale(), i.h() as f32 / c.scale()), 1.);
        }
        // A trace of dust in the grooves: by this one sees that the whole record turns.
        for (r, from, long, k) in [(0.9, 0.02, 0.07, 0.1), (0.745, 0.42, 0.05, 0.09), (0.63, 0.7, 0.08, 0.08)] { let from = from + turned / 360.; c.ring(d.x, d.y, d.r * r, 0.75, from, from + long, WHITE.a(k)); }
        let r = d.label();
        match &self.label {
            Some(i) => {
                let i = if l.mono { i.grey.get_or_init(|| grey(&i.own)) } else { &i.own };
                let side = i.w() as f32 / c.scale();
                c.image_turned(i, R::new(d.x - side / 2., d.y - side / 2., side, side), turned, 1.);
            }
            None => {
                // Plain paper in the colour of the card, with a line around it and a small print.
                let on = if l.forced.is_some() { l.plate } else if l.mono { Colour::hex(0x1c1c1e) } else { l.plate };
                c.circle(d.x, d.y, r, l.g(l.red));
                c.ring(d.x, d.y, r - 3., 0.75, 0., 1., on.a(0.45));
                for (from, long, at) in [(-0.09, 0.18, 0.66), (-0.055, 0.11, 0.5), (0.445, 0.11, 0.66)] { let from = from + turned / 360.; c.ring_round(d.x, d.y, r * at, 1.5, from, from + long, on.a(0.6)); }
            }
        }
        let spot = d.all();
        if self.now.is_some() && x.hot(spot) {
            // Under the mouse the label says what a click does.
            c.circle(d.x, d.y, r, BLACK.a(if x.down(spot) { 0.72 } else { 0.58 }));
            c.symbol(if self.playing() { "pause" } else { "play" }, 20., d.x, d.y, WHITE);
        } else {
            c.circle(d.x, d.y, 3., BLACK.a(0.45));
            c.circle(d.x, d.y, 2.1, l.g(Colour::hex(0xe9e6e1)));
        }
        arm(c, &d, self.lean(&d, ms, x.d.calm), l, all);
        if !wide { return; }
        let Some(m) = &self.now else { t(c, "Nothing Playing", f(15., 600).em(-0.01), LEFT, 72., WIDE, 20., l.ink); return };
        let timed = m.long > 0;
        let bold = f(15., 600).em(-0.01).line(19.);
        let n = c.broken(Record::title(m), &bold, WIDE, 2).len().max(1) as f32;
        // Without a line below it the words stand in the middle.
        let high = n * 19. + if m.artist.is_empty() { 0. } else { 19. };
        let top = if timed { 34. + (76. - high) / 2. - 8. } else { 82. - high / 2. };
        c.lines(Record::title(m), &bold, R::new(LEFT, top, WIDE, n * 19.), l.ink, Align::Left, 2);
        t(c, &m.artist, f(12., 500), LEFT, top + n * 19. + 3., WIDE, 16., l.ink2);
        if !timed { return; }
        c.fill(LINE, 1.5, l.ink.a(0.16));
        let gone = (WIDE * self.part(ms) * c.scale()).round() / c.scale();
        c.save(); c.clip(LINE, 1.5); c.fill(R { w: gone, ..LINE }, 0., l.g(l.red)); c.restore();
        let small = f(11., 500).tabular();
        let pos = self.pos(ms).floor();
        t(c, &minutes(pos), small, LEFT, LINE.bottom() + 5., 60., 15., l.ink2);
        end(c, &format!("\u{2212}{}", minutes(self.long() - pos)), small, LEFT + WIDE - 70., LINE.bottom() + 5., 70., 15., l.ink2);
    }
    fn key(&self, x: &Ctx) -> u64 {
        let ms = x.now.ms;
        let song = self.now.as_ref().map(|m| (&m.title, &m.artist, &m.app, m.long));
        let spot = Deck::of(x.size()).all();
        let mouse = (x.hot(spot), x.down(spot));
        // What turns is drawn by `moves`; else only the seconds count, and the arm.
        let still = (self.turned(self.turns.unwrap_or(ms)).to_bits(), self.step(ms), if x.size() == "m" { self.pos(ms) as i64 } else { 0 });
        let swings = self.swing.is_some_and(|s| ms - s < SWING);
        hash(&(song, self.playing(), self.turns.is_some(), swings, still, self.made, self.label.as_ref().map(|l| l.of), mouse, x.word("colour")))
    }
    /// Only a record that turns moves by itself. Standing still for less motion it follows the news of the player.
    fn next(&self, x: &Ctx) -> Option<i64> { self.turns.and_then(|_| self.still(x)) }
    /// The disc; while the arm swings all of the card.
    fn moves(&self, x: &Ctx) -> Option<R> {
        self.turns?;
        let (w, h) = super::board::css(x.size());
        Some(if self.swing.is_some_and(|s| x.now.ms - s < SWING) { R::new(0., 0., w, h) } else { Deck::of(x.size()).all() })
    }
    fn wants(&self, _x: &Ctx) -> Vec<Want> { self.now.as_ref().and_then(|m| m.art).map(Want::Cover).into_iter().collect() }
    fn spots(&self, x: &Ctx) -> Vec<Spot> { if self.now.is_some() { vec![Spot { r: Deck::of(x.size()).all(), act: Act::Media("playpause") }] } else { vec![] } }
    fn took(&mut self, a: &Act, x: &Ctx) {
        if *a != Act::Media("playpause") || self.now.is_none() { return; }
        let (on, p) = (!self.playing(), self.pos(x.now.ms));
        (self.wish, self.base, self.since, self.swing) = (Some((on, x.now.ms + TRUST)), p, x.now.ms, on.then_some(x.now.ms));
        self.spin(on && !x.d.calm, x.now.ms);
    }
    fn done(&mut self, a: &Act, ok: bool, x: &Ctx) {
        if *a != Act::Media("playpause") || ok || self.wish.is_none() { return; }
        // It did not work: as it was before.
        (self.base, self.since, self.wish) = (self.pos(x.now.ms), x.now.ms, None);
        self.spin(self.playing() && !x.d.calm, x.now.ms);
    }
    fn names(&self, x: &Ctx) -> Vec<Name> {
        let (spot, wide) = (Deck::of(x.size()).all(), x.size() == "m");
        let Some(m) = &self.now else { return vec![if wide { words(R::new(LEFT, 72., WIDE, 20.), "Nothing Playing") } else { say("record", Role::Image, spot, "Nothing Playing") }] };
        let mut out = vec![say("play", Role::Button, spot, if self.playing() { "Pause" } else { "Play" })];
        let line = |key, r, text: &str| say(key, Role::Text, r, text);
        // The small card shows no words, but a reader wants to know which song it is.
        out.push(line("title", if wide { R::new(LEFT, 30., WIDE, 38.) } else { R::new(16., 16., 100., 16.) }, Record::title(m)));
        if !m.artist.is_empty() { out.push(line("artist", if wide { R::new(LEFT, 72., WIDE, 16.) } else { R::new(16., 34., 100., 16.) }, &m.artist)); }
        if wide && m.long > 0 { out.push(say("time", Role::Image, R::new(LEFT, 118., WIDE, 26.), format!("{} of {}", minutes(self.pos(x.now.ms)), minutes(self.long())))); }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::when::Now;
    use crate::widgets::Item;
    fn song(at: u32, playing: bool) -> Media { Media { title: "A".into(), playing, at, long: 200, art: Some(1), ..Default::default() } }
    fn data(m: Option<Media>, calm: bool) -> Data {
        let mut d = Data { status: Some(Status { media: m, ..Default::default() }), calm, ..Default::default() };
        d.pics.insert(Want::Cover(1), super::super::sample::pic(&Want::Cover(1), 1.5).map(Pic::new));
        d
    }
    fn item(size: &str) -> Item { Item { kind: "record".into(), size: size.into(), ..Default::default() } }
    fn at<'a>(i: &'a Item, d: &'a Data, ms: i64) -> Ctx<'a> { Ctx { item: i, d, now: Now { ms, ..Default::default() }, mouse: None, press: None, scale: 1.5 } }
    #[test]
    fn it_turns_only_while_it_plays_and_never_jumps() {
        let (i, plays, waits) = (item("s"), data(Some(song(10, true)), false), data(Some(song(12, false)), false));
        let mut r = Record::default();
        r.hear(&at(&i, &plays, 1000));
        assert_eq!((r.turned(1000), r.turned(1900), r.next(&at(&i, &plays, 1900)), r.moves(&at(&i, &plays, 1900))), (0., 180., Some(2000), Some(Deck::of("s").all())));
        assert!(r.key(&at(&i, &plays, 1900)) == r.key(&at(&i, &plays, 1950)) && r.key(&at(&i, &plays, 1900)) != r.key(&at(&i, &plays, 2010)), "the disc is not in it, the arm is");
        r.hear(&at(&i, &waits, 2000));
        assert_eq!((r.turned(2000), r.turned(99_000), r.next(&at(&i, &waits, 2000))), (200., 200., None), "it stays as it was");
        assert_eq!(r.moves(&at(&i, &waits, 2000)), None);
        assert_eq!(r.key(&at(&i, &waits, 2000)), r.key(&at(&i, &waits, 9000)));
        r.hear(&at(&i, &plays, 9000));
        assert_eq!((r.turned(9000), r.turned(9100)), (200., 220.));
        let calm = data(Some(song(10, true)), true);
        r.hear(&at(&i, &calm, 9200));
        assert_eq!((r.turned(9500), r.next(&at(&i, &calm, 9500))), (240., None));
        r.hear(&at(&i, &data(None, false), 9600));
        assert_eq!((r.next(&at(&i, &plays, 9600)), r.spots(&at(&i, &plays, 9600)).len()), (None, 0));
    }
    #[test]
    fn it_stops_when_the_song_is_over_whatever_the_player_says() {
        let (i, mut d) = (item("m"), data(Some(song(190, true)), false));
        let mut r = Record::default();
        r.hear(&at(&i, &d, 1000));
        r.hear(&at(&i, &d, 10_900));
        assert_eq!((r.next(&at(&i, &d, 10_900)), r.moves(&at(&i, &d, 10_900)).is_some()), (Some(11_000), true));
        r.hear(&at(&i, &d, 11_000));
        assert_eq!((r.next(&at(&i, &d, 11_000)), r.moves(&at(&i, &d, 11_000))), (None, None));
        // From the beginning, and a station that has no end.
        d.status = Some(Status { media: Some(song(0, true)), ..Default::default() });
        r.hear(&at(&i, &d, 60_000));
        assert!(r.moves(&at(&i, &d, 60_000)).is_some());
        d.status = Some(Status { media: Some(Media { long: 0, ..song(0, true) }), ..Default::default() });
        let mut r = Record::default();
        for ms in [1000, 9_000_000] { r.hear(&at(&i, &d, ms)); assert!(r.moves(&at(&i, &d, ms)).is_some() && r.next(&at(&i, &d, ms)).is_none()); }
    }
    #[test]
    fn a_press_shows_at_once() {
        let (i, plays) = (item("m"), data(Some(song(10, true)), false));
        let mut r = Record::default();
        r.hear(&at(&i, &plays, 0));
        r.took(&Act::Media("playpause"), &at(&i, &plays, 1500));
        assert_eq!((r.playing(), r.pos(1500), r.turned(5000), r.next(&at(&i, &plays, 1500))), (false, 11.5, 300., None));
        r.done(&Act::Media("playpause"), false, &at(&i, &plays, 1600));
        assert!(r.playing() && r.turned(1600) == 300., "the player did not take it");
    }
    #[test]
    fn the_needle_stands_where_the_song_is() {
        for size in ["s", "m"] {
            let d = Deck::of(size);
            let needle = |turn: f32| (d.pin.0 - d.arm * turn.sin(), d.pin.1 + d.arm * turn.cos());
            let far = |k: Option<f32>| { let p = needle(d.lean(k)); (p.0 - d.x).hypot(p.1 - d.y) / d.r };
            assert!((far(Some(0.)) - OUTER).abs() < 1e-3 && (far(Some(1.)) - INNER).abs() < 1e-3 && (far(Some(0.5)) - 0.72).abs() < 1e-3);
            assert!(far(None) > 1.1 && far(Some(1.)) > LABEL);
            let (w, _) = super::super::board::css(size);
            assert!(needle(d.lean(None)).0 < if size == "s" { w - 10. } else { LEFT - 8. });
        }
    }
    #[test]
    fn drawing_is_cheap_after_the_first_time() {
        for size in ["s", "m"] {
            let (i, d) = (item(size), data(Some(song(60, true)), false));
            let mut r = Record::default();
            let t = std::time::Instant::now();
            r.hear(&at(&i, &d, 0));
            let first = t.elapsed();
            let look = Look::new(Wish { dark: true, ..Default::default() }, 0., None);
            // With `EndDraw`, which does the work; the same without the card is taken off.
            let time = |n: i64| { let t = std::time::Instant::now(); render(344., 164., 1.5, |c| for k in 0..n { draw(&r, c, &at(&i, &d, 1000 + k * 50), &look); }); t.elapsed().as_secs_f64() * 1000. };
            time(1);
            let (none, many) = (time(0), time(200));
            println!("{size}: made in {:.1} ms, then {:.3} ms for each picture", first.as_secs_f64() * 1000., (many - none) / 200.);
            // Far more than it takes: a slow PC must not fail here, only a picture that is made anew each time.
            assert!((many - none) / 200. < 12.);
        }
    }
}
