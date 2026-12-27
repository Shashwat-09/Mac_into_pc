//! Batteries, Activity and Now Playing, after ui/widgets/faces/batteries.js, system.js, music.js and live.css.
use super::kit::*;
use vt_draw::{Align, Canvas, Colour, Name, Role, R};

/// A sign on a field of 24, drawn with lines.
fn line_sign(c: &mut Canvas, d: &str, r: R, width: f32, k: Colour) { let r = c.snap(r); c.svg_line(d, 24., 24., r, width, k); }
/// A share of a whole from 12 o'clock on; `gap`: so many percent stay free on each side of it.
fn share_ring(c: &mut Canvas, r: R, v: Option<f32>, gap: f32, track: Colour, k: Colour) {
    let (cx, cy) = r.mid();
    c.ring(cx, cy, r.w / 2., 5., 0., 1., track);
    let v = v.unwrap_or(0.).clamp(0., 100.);
    if v > 0. { let from = gap / 100.; c.ring_round(cx, cy, r.w / 2., 5., from, from + v * (100. - 2. * gap) / 10_000., k); }
}

// ---------- Batteries ----------
const LAPTOP: &str = "M6.3 5h11.4a1.8 1.8 0 0 1 1.8 1.8v6.9a1.8 1.8 0 0 1-1.8 1.8h-11.4a1.8 1.8 0 0 1-1.8-1.8v-6.9a1.8 1.8 0 0 1 1.8-1.8zM2.5 18.7h19";
const HEADPHONES: &str = "M4.6 15v-2.6a7.4 7.4 0 0 1 14.8 0V15M5.1 14h.6a1.7 1.7 0 0 1 1.7 1.7v2.6a1.7 1.7 0 0 1-1.7 1.7h-.6a1.7 1.7 0 0 1-1.7-1.7v-2.6a1.7 1.7 0 0 1 1.7-1.7zM18.3 14h.6a1.7 1.7 0 0 1 1.7 1.7v2.6a1.7 1.7 0 0 1-1.7 1.7h-.6a1.7 1.7 0 0 1-1.7-1.7v-2.6a1.7 1.7 0 0 1 1.7-1.7z";
const MOUSE: &str = "M12 3.4h0a5 5 0 0 1 5 5v7.2a5 5 0 0 1-5 5h0a5 5 0 0 1-5-5v-7.2a5 5 0 0 1 5-5zM12 7v3.2";
const KEYBOARD: &str = "M4.6 6.4h14.8a2.2 2.2 0 0 1 2.2 2.2v6.8a2.2 2.2 0 0 1-2.2 2.2h-14.8a2.2 2.2 0 0 1-2.2-2.2v-6.8a2.2 2.2 0 0 1 2.2-2.2zM6.3 10.2h.01M9.2 10.2h.01M12 10.2h.01M14.8 10.2h.01M17.7 10.2h.01M8.6 14h6.8";
const PHONE: &str = "M9.4 2.8h5.2a2.4 2.4 0 0 1 2.4 2.4v13.6a2.4 2.4 0 0 1-2.4 2.4h-5.2a2.4 2.4 0 0 1-2.4-2.4v-13.6a2.4 2.4 0 0 1 2.4-2.4zM10.7 18.2h2.6";
const PEN: &str = "M4.4 19.6l1-4.5L16.3 4.2a1.9 1.9 0 0 1 2.7 0l.8.8a1.9 1.9 0 0 1 0 2.7L8.9 18.6zM14.2 6.3l3.5 3.5";
const GAMEPAD: &str = "M7.6 7.2h8.8a5 5 0 0 1 4.9 4.1l.7 3.7a2.4 2.4 0 0 1-4.3 1.9l-1.6-2.1H7.9l-1.6 2.1A2.4 2.4 0 0 1 2 15l.7-3.7a5 5 0 0 1 4.9-4.1zM8.4 9.7v3M6.9 11.2h3M14.6 12.3h.01M16.7 10.3h.01";
const OTHER: &str = "M5.4 7.6h11.2a2.4 2.4 0 0 1 2.4 2.4v4a2.4 2.4 0 0 1-2.4 2.4h-11.2a2.4 2.4 0 0 1-2.4-2.4v-4a2.4 2.4 0 0 1 2.4-2.4zM21.6 10.8v2.4M6.4 10.6v2.8M9.6 10.6v2.8";
const BOLT: &str = "M7 .6 2.4 6.9h2.9L4.7 11.4 9.6 5H6.5z";
fn sign_of(kind: &str) -> &'static str { match kind { "laptop" => LAPTOP, "headphones" => HEADPHONES, "mouse" => MOUSE, "keyboard" => KEYBOARD, "phone" => PHONE, "pen" => PEN, "gamepad" => GAMEPAD, _ => OTHER } }

#[derive(Debug, Clone, PartialEq, Hash)]
struct Charge { name: String, kind: String, percent: u8, charging: bool, first: bool }
/// This PC first, then the others by name. Of more than four those that need a cable first.
fn charges(d: &Data) -> Vec<Charge> {
    let mut all: Vec<Charge> = d.status.iter().filter_map(|s| s.battery).map(|(p, charging)| Charge { name: "Laptop".into(), kind: "laptop".into(), percent: p.min(100), charging, first: true }).collect();
    all.extend(d.devices.iter().map(|v| Charge { name: if v.name.is_empty() { "Device".into() } else { v.name.clone() }, kind: v.kind.clone(), percent: v.percent.min(100), charging: false, first: false }));
    all.sort_by_key(|c| (!c.first, c.percent));
    all.truncate(4);
    all.sort_by_cached_key(|c| (!c.first, by_name(&c.name)));
    all
}
/// For sorting: letters without regard to large and small ones, numbers by their worth.
pub fn by_name(s: &str) -> Vec<(u64, String)> {
    let (mut out, mut word, mut n) = (vec![], String::new(), None::<u64>);
    for ch in s.to_lowercase().chars() {
        if let Some(d) = ch.to_digit(10) { if n.is_none() && !word.is_empty() { out.push((u64::MAX, std::mem::take(&mut word))); } n = Some(n.unwrap_or(0).saturating_mul(10).saturating_add(d.into())); }
        else { if let Some(v) = n.take() { out.push((v, String::new())); } word.push(ch); }
    }
    if let Some(v) = n { out.push((v, String::new())); }
    if !word.is_empty() { out.push((u64::MAX, word)); }
    out
}
pub struct Batteries;
impl Batteries {
    fn ring(m: bool, i: usize) -> R { if m { R::new(16. + i as f32 * 84., 37.5, 60., 60.) } else { R::new(16. + (i % 2) as f32 * 76., 16. + (i / 2) as f32 * 76., 56., 56.) } }
    const NONE: [&str; 2] = ["No Batteries", "Bluetooth devices that tell their charge appear here."];
}
impl Card for Batteries {
    fn names(&self, x: &Ctx) -> Vec<Name> {
        let (all, (w, _)) = (charges(x.d), super::board::css(x.size()));
        if all.is_empty() { return Batteries::NONE.into_iter().enumerate().map(|(i, s)| words(R::new(16., 70. + 20. * i as f32, w - 32., 16. + 14. * i as f32), s)).collect(); }
        all.into_iter().enumerate().map(|(i, c)| say(("battery", i, &c.name), Role::Image, Batteries::ring(x.size() == "m", i), format!("{}, {} percent{}", c.name, c.percent, if c.charging { ", charging" } else { "" })).help(format!("{}, {}%", c.name, c.percent))).collect()
    }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) {
        let all = charges(x.d);
        let m = x.size() == "m";
        if all.is_empty() {
            let w: f32 = if m { 312. } else { 132. };
            let (font, line) = (f(11., 500).line(14.), 14.);
            let (text, room) = (Batteries::NONE[1], w.min(200.));
            let n = c.broken(text, &font, room, 9).len() as f32;
            let top = 16. + (132. - (32. + 4. + 16. + 4. + n * line)) / 2.;
            line_sign(c, OTHER, R::new(16. + (w - 32.) / 2., top, 32., 32.), 1.6, l.ink2);
            mid(c, Batteries::NONE[0], f(13., 600), 16., top + 36., w, 16., l.ink);
            even(c, text, font, 16. + (w - room) / 2., top + 56., room, l.ink2, Align::Centre);
            return;
        }
        let side = if m { 60. } else { 56. };
        for i in 0..4 {
            let b = Batteries::ring(m, i);
            let (r, v) = (c.snap(b), all.get(i));
            let k = match v {
                _ if l.forced.is_some() => l.forced.map_or(l.ink, |s| s.light),
                _ if l.mono => WHITE,
                Some(v) if v.percent <= 10 => l.of(Colour::hex(0xff5a52), Colour::hex(0xd70015)),
                Some(v) if v.percent <= 20 => l.of(Colour::hex(0xffd600), Colour::hex(0xa87900)),
                _ => l.of(Colour::hex(0x30d158), Colour::hex(0x178a38)),
            };
            let charging = v.is_some_and(|v| v.charging);
            share_ring(c, r, v.map(|v| v.percent as f32), if charging { 7. } else { 0. }, l.line, k);
            if charging {
                // The ring makes room for the bolt, whatever lies behind the card.
                let card = R::new(0., 0., if m { 344. } else { 164. }, 164.);
                c.crisp(false);
                l.ground(c, Ground::Plate(l.plate), card, R::new(r.x + side / 2. - 8.8, r.y + 2. - 8.8, 17.6, 17.6), 8.8);
                c.crisp(true);
                let b = c.snap(R::new(b.x + side / 2. - 7., b.y - 5., 14., 14.));
                c.svg(BOLT, 12., 12., b, l.ink);
            }
            let Some(v) = v else { continue };
            line_sign(c, sign_of(&v.kind), R::new(b.x + (side - 26.) / 2., b.y + (side - 26.) / 2., 26., 26.), 1.6, l.ink);
            if m { mid(c, &format!("{}%", v.percent), f(17., 600).em(-0.01).tabular(), b.x - 10., b.y + 69., 80., 20., l.ink); }
        }
    }
    fn key(&self, x: &Ctx) -> u64 { hash(&charges(x.d)) }
}

// ---------- Activity ----------
const CHIP: &str = "M8.4 6h7.2A2.4 2.4 0 0 1 18 8.4v7.2a2.4 2.4 0 0 1-2.4 2.4H8.4A2.4 2.4 0 0 1 6 15.6V8.4A2.4 2.4 0 0 1 8.4 6zM10 10h4v4h-4zM9.5 3v3M14.5 3v3M9.5 18v3M14.5 18v3M3 9.5h3M3 14.5h3M18 9.5h3M18 14.5h3";
const STICK: &str = "M3.4 7h17.2a.9.9 0 0 1 .9.9v2.2a1.7 1.7 0 0 0 0 3.4v2.6a.9.9 0 0 1-.9.9H3.4a.9.9 0 0 1-.9-.9v-2.6a1.7 1.7 0 0 0 0-3.4V7.9a.9.9 0 0 1 .9-.9zM7.4 10.2v3M12 10.2v3M16.6 10.2v3";
const SPAN: i64 = 120_000;
const MOST: usize = 60;
/// The app is silent while nothing changes, so a short silence is no gap, a long one is.
const GAP: i64 = 9000;
/// One more reading of the processor, for the line of the last two minutes.
pub fn remember(past: &mut Vec<(i64, u8)>, t: i64, v: u8) {
    if past.last().is_some_and(|p| t < p.0) { past.clear(); } // the clock of the PC was set back
    match past.last_mut() { Some(p) if t - p.0 < 1000 => p.1 = v, _ => past.push((t, v)) }
    let old = past.iter().take_while(|p| p.0 < t - SPAN).count().max(past.len().saturating_sub(MOST));
    past.drain(..old);
}
/// Its pieces, in a box of 148 x 84.
fn line(past: &[(i64, u8)], now: i64) -> Vec<Vec<(f32, f32)>> {
    let Some(last) = past.last().map(|p| p.0) else { return vec![] };
    let end = if now - last < GAP { last } else { now };
    let (mut out, mut was): (Vec<Vec<(f32, f32)>>, Option<i64>) = (vec![], None);
    for &(t, v) in past.iter().filter(|p| p.0 >= end - SPAN) {
        let p = (148. - (end - t) as f32 / SPAN as f32 * 148., 84. - f32::from(v.min(100)) / 100. * 84.);
        match out.last_mut() { Some(l) if was.is_some_and(|w| t - w < GAP) => l.push(p), _ => out.push(vec![p]) }
        was = Some(t);
    }
    out
}
/// Counted as in our Finder: a GB is 1,000 MB.
fn free(n: u64) -> String { let n = n as f64; if n >= 999.5e9 { format!("{:.1} TB free", n / 1e12) } else if n >= 9.95e9 { format!("{} GB free", (n / 1e9).round()) } else { format!("{:.1} GB free", n / 1e9) } }
pub struct System;
impl System {
    fn colours(l: &Look) -> [Colour; 3] {
        if let Some(s) = l.forced { return [s.light; 3]; }
        if l.mono { return [WHITE; 3]; }
        [l.of(Colour::hex(0x3ba0ff), Colour::hex(0x0070e0)), l.of(Colour::hex(0x30d158), Colour::hex(0x178a38)), l.of(Colour::hex(0xff9f3d), Colour::hex(0xc25a00))]
    }
    fn disk(d: &Data) -> Option<(f32, String)> {
        let d = d.disks.iter().find(|d| d.path.to_lowercase().starts_with("c:")).or(d.disks.first()).filter(|d| d.total > 0)?;
        Some(((100. - d.free as f32 / d.total as f32 * 100.).round(), free(d.free)))
    }
}
/// Where the processor and the memory take a click.
fn meters(size: &str) -> [R; 2] { if size == "s" { [R::new(8., 20., 74., 124.), R::new(82., 20., 74., 124.)] } else { [R::new(8., 8., 164., 148.), R::new(172., 8., 164., 78.)] } }
fn aloud(v: Option<f32>) -> String { v.map_or("not known".into(), |v| format!("{} percent", v.round())) }
fn pct(v: Option<u8>) -> String { v.map_or("–".into(), |v| format!("{}%", v.min(100))) }
impl Card for System {
    /// Both lead to the Task Manager; the storage only tells.
    fn spots(&self, x: &Ctx) -> Vec<Spot> { meters(x.size()).into_iter().map(|r| Spot { r, act: Act::Tasks }).collect() }
    fn names(&self, x: &Ctx) -> Vec<Name> {
        let (s, [cpu, mem]) = (x.d.status.as_ref(), meters(x.size()));
        let (used, stick) = (s.map(|s| f32::from(s.cpu.min(100))), s.map(|s| f32::from(s.mem.min(100))));
        let button = |key: &str, r: R, text: String| say(key, Role::Button, r, format!("{text}. Opens Task Manager"));
        let mut out = vec![button("cpu", cpu, format!("Processor, {}", aloud(used)))];
        if x.size() == "s" { out.push(button("mem", mem, format!("Memory, {}", aloud(stick)))); return out; }
        out.push(say("graph", Role::Image, R::new(16., 56., 148., 84.), format!("The processor over the last two minutes, now {}", aloud(used))));
        let gb = s.filter(|s| s.whole_gb > 0.).map_or(String::new(), |s| format!(", {:.1} of {:.1} GB", s.used_gb, s.whole_gb));
        out.push(button("mem", mem, format!("Memory, {}{gb}", aloud(stick))));
        let disk = System::disk(x.d);
        out.push(say("disk", Role::Text, R::new(180., 96., 148., 52.), format!("Storage, {}{}", aloud(disk.as_ref().map(|d| d.0)), disk.map_or(String::new(), |d| format!(", {}", d.1)))));
        out
    }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) {
        let ([cpu, mem, disk], s) = (System::colours(l), x.d.status.as_ref());
        for r in meters(x.size()) { if x.down(r) { c.fill(r, 16., l.fill); } }
        if x.size() == "s" {
            for (i, (name, v, k, sign)) in [("Processor", s.map(|s| s.cpu), cpu, CHIP), ("Memory", s.map(|s| s.mem), mem, STICK)].into_iter().enumerate() {
                let left = 16. + i as f32 * 70.;
                let r = R::new(left + 1., 30.5, 60., 60.);
                let b = c.snap(r);
                share_ring(c, b, v.map(f32::from), 0., l.line, k);
                line_sign(c, sign, R::new(r.x + 17., r.y + 17., 26., 26.), 1.6, l.ink);
                mid(c, &pct(v), f(17., 600).em(-0.01).tabular(), left, 99.5, 62., 20., l.ink);
                mid(c, name, f(11., 500).tabular(), left - 4., 119.5, 70., 14., l.ink2);
            }
            return;
        }
        let (bold, small) = (f(13., 600), f(11., 500).tabular());
        t(c, "Processor", bold, 16., 16., 100., 16., l.ink);
        end(c, &pct(s.map(|s| s.cpu)), bold.tabular(), 100., 16., 64., 16., l.ink);
        for y in [56., 98., 139.] { c.fill(R::new(16., y, 148., 1.), 0., l.line); }
        for piece in line(&x.d.past, x.now.ms) {
            let mut d = format!("M{:.1} {:.1}", piece[0].0, piece[0].1);
            if piece.len() == 1 { d += "h.1"; }
            for p in &piece[1..] { d += &format!("L{:.1} {:.1}", p.0, p.1); }
            c.svg_line(&d, 148., 84., R::new(16., 56., 148., 84.), 2., cpu);
        }
        let known = s.filter(|s| s.whole_gb > 0.);
        let rows = [
            ("Memory", s.map(|s| f32::from(s.mem)), known.map(|s| format!("{:.1} of {:.1} GB", s.used_gb, s.whole_gb)), mem, 16.),
            ("Storage", System::disk(x.d).map(|d| d.0), System::disk(x.d).map(|d| d.1), disk, 96.),
        ];
        for (name, v, words, k, y) in rows {
            t(c, name, bold, 180., y, 148., 16., l.ink);
            let b = R::new(180., y + 23., 148., 8.);
            c.fill(b, 4., l.line);
            let wide = 148. * v.unwrap_or(0.).clamp(0., 100.) / 100.;
            if wide > 0. { c.save(); c.clip(b, 4.); c.fill(R::new(180. + wide - 148., y + 23., 148., 8.), 4., k); c.restore(); }
            t(c, words.as_deref().unwrap_or("–"), small, 180., y + 38., 148., 14., l.ink2);
        }
    }
    fn key(&self, x: &Ctx) -> u64 {
        let s = x.d.status.as_ref();
        let small = (s.map(|s| (s.cpu, s.mem)), x.size() == "s");
        if small.1 { return hash(&small); }
        hash(&(small, s.map(|s| ((s.used_gb * 10.) as i32, (s.whole_gb * 10.) as i32)), System::disk(x.d).map(|d| (d.0 as i32, d.1)), x.d.past.last(), x.d.past.len()))
    }
}

// ---------- Now Playing ----------
/// How long a pressed button is believed while the player still tells the old state.
const TRUST: i64 = 4000;
/// Always white on a dark ground of its own.
const INK2: Colour = WHITE.a(0.9);
const LINE: Colour = WHITE.a(0.28);
/// In clear glass the page lays the cover and its shade into the padding instead of over the whole card: its grey filter makes the box of the
/// song the one that counts. Kept, so that both look the same; 0 mends it.
pub const SLIP: f32 = 0.; // 16 is what the page does, by mistake

#[derive(Default)]
pub struct Music {
    now: Option<Media>, song: (String, String, String),
    /// The place in the song by our own count: seconds, and since when (ms).
    base: f64, since: i64,
    /// Pressed: play or pause, and until when that is believed.
    wish: Option<(bool, i64)>, jump: Option<i64>, before: Option<(bool, f64, i64)>, turn: u32,
}
impl Music {
    fn playing(&self) -> bool { self.now.as_ref().is_some_and(|m| self.wish.map_or(m.playing, |w| w.0)) }
    fn pos(&self, ms: i64) -> f64 {
        let long = self.now.as_ref().map_or(0., |m| f64::from(m.long));
        (self.base + if self.playing() { (ms - self.since).max(0) as f64 / 1000. } else { 0. }).min(if long > 0. { long } else { f64::INFINITY })
    }
    fn update(&mut self, m: Option<&Media>, ms: i64) {
        let Some(m) = m else { *self = Music::default(); return };
        let song = (m.title.clone(), m.artist.clone(), m.app.clone());
        let fresh = self.now.is_none() || song != self.song;
        let (mine, p) = (if fresh { -1. } else { self.pos(ms) }, f64::from(m.at));
        if fresh || self.jump.is_some_and(|j| ms > j) { self.jump = None; }
        if self.wish.is_some_and(|w| fresh || m.playing == w.0 || ms > w.1) { self.wish = None; }
        (self.now, self.song) = (Some(m.clone()), song);
        // Whole seconds are told: our own count goes on while it agrees, so the line never jumps back.
        self.base = if self.jump.is_some() || (mine >= p && mine <= p + 1.) { mine } else { p };
        self.since = ms;
    }
    fn wide(&self, ms: i64) -> f32 { self.now.as_ref().filter(|m| m.long > 0).map_or(0., |m| (self.pos(ms) / f64::from(m.long)) as f32) }
    const PLAY_S: R = R::new(118., 12., 34., 34.);
    const KEYS: [R; 3] = [R::new(183., 117., 28., 28.), R::new(229., 114., 34., 34.), R::new(281., 117., 28., 28.)];
}
/// Two colours made from the name, always the same for a song.
fn plain(m: &Media, l: &Look) -> Vec<(f32, Colour)> {
    let h = (number_of(&format!("{}{}", m.title, m.artist)) % 360) as f32;
    oklch_stops((0.56, 0.13, h), (0.36, 0.11, h + 50.)).into_iter().map(|(at, k)| (at, l.g(k))).collect()
}
/// A picture that fills a box, what sticks out at two sides is cut off.
pub fn cover(c: &mut Canvas, i: &vt_draw::Image, r: R, radius: f32, high: f32) {
    let (iw, ih) = (i.w() as f32, i.h() as f32);
    if iw < 1. || ih < 1. { return; }
    let k = (r.w / iw).max(r.h / ih);
    let (w, h) = (iw * k, ih * k);
    c.image_window(i, R::new(r.x + (r.w - w) / 2., r.y + (r.h - h) * high, w, h), r, radius, 1.);
}
/// "1:22"
fn minutes(s: f64) -> String { let s = s.max(0.) as u64; format!("{}:{:02}", s / 60, s % 60) }
impl Card for Music {
    fn names(&self, x: &Ctx) -> Vec<Name> {
        let Some(m) = &self.now else { return vec![words(R::new(16., 93., 132., 16.), "Not Playing")] };
        let title = if !m.title.is_empty() { &m.title } else if !m.app.is_empty() { &m.app } else { "Unknown Title" };
        let play = |r| say("play", Role::Button, r, if self.playing() { "Pause" } else { "Play" });
        let small = x.size() == "s";
        let mut out = if small { vec![play(Music::PLAY_S)] } else { vec![] };
        let (left, top) = if small { (16., 118.) } else { (164., 16.) };
        out.push(say("title", Role::Text, R::new(left, top, 132., 16.), title));
        if !m.artist.is_empty() { out.push(say("artist", Role::Text, R::new(left, if small { 134. } else { 34. }, 132., 14.), &m.artist)); }
        if small { return out; }
        if m.long > 0 { out.push(say("time", Role::Image, R::new(164., 96., 164., 12.), format!("{} of {}", minutes(self.pos(x.now.ms)), minutes(f64::from(m.long))))); }
        out.extend([say("prev", Role::Button, Music::KEYS[0], "Previous Track"), play(Music::KEYS[1]), say("next", Role::Button, Music::KEYS[2], "Next Track")]);
        out
    }
    fn hear(&mut self, x: &Ctx) { let m = x.d.status.as_ref().and_then(|s| s.media.as_ref()); if m.is_some() != self.now.is_some() || m != self.now.as_ref() { self.update(m, x.now.ms); } }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) {
        let small = x.size() == "s";
        let Some(m) = &self.now else {
            let w = if small { 132. } else { 312. };
            c.symbol("music", 30., 16. + w / 2., 70., l.ink2);
            mid(c, "Not Playing", f(13., 600), 16., 93., w, 16., l.ink);
            return;
        };
        let (title, slip) = (if !m.title.is_empty() { &m.title } else if !m.app.is_empty() { &m.app } else { "Unknown Title" }, if l.mono { SLIP } else { 0. });
        let (bold, thin) = (f(13., 600), f(11., 500));
        let picture = m.art.and_then(|a| x.d.pic(&Want::Cover(a), l));
        let sign = if self.playing() { "pause" } else { "play" };
        let press = |c: &mut Canvas, b: R, sign: &str, ground: Option<Colour>| {
            c.save();
            if x.down(b) { c.opacity(0.7); if !l.calm { c.zoom(0.92, b.x + b.w / 2., b.y + b.h / 2.); } }
            if let Some(k) = ground { c.fill(b, b.w / 2., k); }
            c.symbol(sign, 17., b.x + b.w / 2., b.y + b.h / 2., WHITE);
            c.restore();
        };
        if small {
            let b = R::new(slip, slip, 164. - 2. * slip, 164. - 2. * slip);
            let round = if slip > 0. { 0. } else { ROUND };
            match picture {
                Some(i) => cover(c, i, b, round, 0.5),
                None => { c.gradient(b, round, 150., &plain(m, l)); c.symbol("music", 46., b.x + b.w / 2., b.y + (b.h - 36.) / 2., WHITE); }
            }
            c.gradient(b, ROUND, 180., &[(0., BLACK.a(0.)), (0.34, BLACK.a(0.)), (0.66, BLACK.a(0.62)), (1., BLACK.a(0.76))]);
            c.stroke(b, ROUND, 0.5, LINE);
            press(c, Music::PLAY_S.moved(-slip, slip), sign, Some(if l.solid && !l.mono { Colour::hex(0x1c1c1e) } else { BLACK.a(0.62) }));
            let y = if m.artist.is_empty() { 132. } else { 118. };
            t(c, title, bold, 16., y, 132., 16., WHITE);
            t(c, &m.artist, thin, 16., 134., 132., 14., INK2);
            return;
        }
        let card = R::new(0., 0., 344., 164.);
        if !l.mono {
            match m.art.and_then(|a| x.d.pic(&Want::Back(a), l)) {
                Some(i) => c.image_window(i, R::new(-40., -40., 424., 244.), card, ROUND, 1.),
                None => {
                    // Softened by 26 px the two colours stay what they are, only a little calmer at the ends.
                    let k: Vec<_> = plain(m, l).into_iter().map(|(at, k)| (at, richer(k))).collect();
                    c.save(); c.clip(card, ROUND); c.gradient(R::new(-40., -40., 424., 244.), 0., 150., &k); c.restore();
                }
            }
            c.fill(card, ROUND, BLACK.a(0.6));
        }
        let b = R::new(16. + slip, 16. + slip, 132., 132. - 2. * slip);
        c.shadow(b, 12., 14., 4., BLACK.a(0.3));
        match picture {
            Some(i) => cover(c, i, b, 12., 0.5),
            None => { c.gradient(b, 12., 150., &plain(m, l)); c.symbol("music", 46., b.x + 66., b.y + b.h / 2., WHITE); }
        }
        let n = c.lines(title, &bold.line(16.), R::new(164., 16., 164., 32.), WHITE, Align::Left, 2) as f32;
        t(c, &m.artist, thin, 164., 18. + n * 16., 164., 14., INK2);
        if m.long > 0 {
            let b = R::new(164., 100., 164., 4.);
            c.fill(b, 2., LINE);
            let wide = (164. * self.wide(x.now.ms) * c.scale()).round() / c.scale();
            c.save(); c.clip(b, 2.); c.fill(R::new(164., 100., wide, 4.), 0., WHITE); c.restore();
        }
        for (b, s, k) in [(Music::KEYS[0], "prev", None), (Music::KEYS[1], sign, Some(WHITE.a(0.2))), (Music::KEYS[2], "next", None)] { press(c, b, s, k); }
    }
    fn key(&self, x: &Ctx) -> u64 {
        // The line moves by less than a pixel in most seconds: only a whole pixel of the screen counts.
        let wide = if x.size() == "m" { (self.wide(x.now.ms) * 164. * x.scale).round() as i32 } else { 0 };
        hash(&(self.now.as_ref().map(|m| (&self.song, m.art, m.long > 0)), self.playing(), wide))
    }
    /// The next pixel of the line. The small card waits for news.
    fn next(&self, x: &Ctx) -> Option<i64> {
        let m = self.now.as_ref().filter(|m| m.long > 0 && x.size() == "m" && self.playing())?;
        let step = (f64::from(m.long) * 1000. / f64::from(164. * x.scale)).max(1000.) as i64;
        (self.pos(x.now.ms) < f64::from(m.long)).then_some(x.now.ms + step)
    }
    fn wants(&self, x: &Ctx) -> Vec<Want> { self.now.as_ref().and_then(|m| m.art).map_or(vec![], |a| if x.size() == "m" { vec![Want::Cover(a), Want::Back(a)] } else { vec![Want::Cover(a)] }) }
    fn spots(&self, x: &Ctx) -> Vec<Spot> {
        if self.now.is_none() { return vec![]; }
        if x.size() == "s" { return vec![Spot { r: Music::PLAY_S, act: Act::Media("playpause") }]; }
        Music::KEYS.into_iter().zip(["prev", "playpause", "next"]).map(|(r, w)| Spot { r, act: Act::Media(w) }).collect()
    }
    /// Shown at once; taken back when the player did not take it. Only the last one pressed decides.
    fn took(&mut self, a: &Act, x: &Ctx) {
        let Act::Media(w) = a else { return };
        self.before = Some((self.playing(), self.pos(x.now.ms), x.now.ms));
        self.turn += 1;
        if *w == "playpause" { let (v, p) = (!self.playing(), self.pos(x.now.ms)); self.wish = Some((v, x.now.ms + TRUST)); (self.base, self.since) = (p, x.now.ms); }
        else { self.jump = Some(x.now.ms + TRUST); (self.base, self.since) = (0., x.now.ms); }
    }
    fn done(&mut self, a: &Act, ok: bool, x: &Ctx) {
        self.turn = self.turn.saturating_sub(1);
        let (Act::Media(_), false, 0, Some((_, p, at))) = (a, ok, self.turn, self.before) else { return };
        (self.wish, self.jump) = (None, None);
        self.base = p + if self.now.as_ref().is_some_and(|m| m.playing) { (x.now.ms - at) as f64 / 1000. } else { 0. };
        self.since = x.now.ms;
    }
}
/// `saturate(1.5)`
fn richer(k: Colour) -> Colour {
    let s = 1.5;
    let m = |a: f32, b: f32, c: f32| (a * k.r + b * k.g + c * k.b).clamp(0., 1.);
    Colour { r: m(0.213 + 0.787 * s, 0.715 - 0.715 * s, 0.072 - 0.072 * s), g: m(0.213 - 0.213 * s, 0.715 + 0.285 * s, 0.072 - 0.072 * s), b: m(0.213 - 0.213 * s, 0.715 - 0.715 * s, 0.072 + 0.928 * s), a: k.a }
}
/// The cover softened for behind the wide card: a quarter of the pixels is enough for something so soft.
pub fn back(i: &vt_draw::Image) -> vt_draw::Image {
    let (iw, ih) = (i.w() as f32, i.h() as f32);
    let k = (424. / iw.max(1.)).max(244. / ih.max(1.));
    let (w, h) = ((424. / k).min(iw).max(1.) as u32, (244. / k).min(ih).max(1.) as u32);
    let small = i.cut((i.w() - w) / 2, (i.h() - h) / 2, w, h).scaled(106, 61).blurred(6.5);
    let bits = small.bits().as_chunks::<4>().0.iter().flat_map(|p| { let k = richer(Colour::rgb(p[2], p[1], p[0])); let n = |v: f32| (v * 255.).round() as u8; [n(k.b), n(k.g), n(k.r), 255] }).collect();
    vt_draw::Image::from_bgra(106, 61, bits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::Device;
    #[test]
    fn the_pc_first_then_what_needs_a_cable() {
        let dev = |n: &str, p| Device { name: n.into(), kind: "mouse".into(), percent: p };
        let mut d = Data { devices: vec![dev("Pen 10", 90), dev("Pen 9", 50), dev("Alpha", 5), dev("Zeta", 95), dev("beta", 60)], status: Some(Status { battery: Some((64, true)), ..Default::default() }), ..Default::default() };
        assert_eq!(charges(&d).iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Laptop", "Alpha", "beta", "Pen 9"], "90 and 95 percent can wait");
        d.status = None;
        assert_eq!(charges(&d).iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Alpha", "beta", "Pen 9", "Pen 10"], "9 before 10");
    }
    #[test]
    fn the_line_of_the_processor_has_gaps_where_nobody_told() {
        let mut p = vec![];
        for i in 0..100 { remember(&mut p, i * 2000, 10); }
        assert!(p.len() == MOST && p[0].0 == 80_000);
        remember(&mut p, 198_500, 20);
        assert_eq!((p.len(), p.last()), (MOST, Some(&(198_000, 20))), "two within a second are one");
        remember(&mut p, 220_000, 30);
        assert_eq!(line(&p, 220_000).len(), 2);
        remember(&mut p, 1000, 5);
        assert_eq!(p, [(1000, 5)], "the clock was set back");
        assert_eq!((free(212_000_000_000), free(1_500_000_000_000), free(4_200_000_000)), ("212 GB free".into(), "1.5 TB free".into(), "4.2 GB free".into()));
    }
    #[test]
    fn the_song_goes_on_by_our_own_count() {
        let song = |at, playing| Media { title: "A".into(), playing, at, long: 200, ..Default::default() };
        let mut m = Music::default();
        m.update(Some(&song(82, true)), 0);
        assert_eq!((m.pos(0), m.pos(2500)), (82., 84.5));
        m.update(Some(&song(84, true)), 2500);
        assert_eq!(m.pos(2500), 84.5, "it does not jump back");
        m.update(Some(&song(150, true)), 3000);
        assert_eq!(m.pos(3000), 150., "somebody has moved it");
        // Pause: believed at once, also while the player still says that it plays.
        m.wish = Some((false, 3000 + TRUST));
        m.update(Some(&song(150, true)), 4000);
        assert!(!m.playing());
        m.update(Some(&song(150, true)), 9000);
        assert!(m.playing(), "after four seconds the player is right");
        m.update(None, 9000);
        assert!(m.now.is_none() && !m.playing());
    }
}
