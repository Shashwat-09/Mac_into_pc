//! The sheet for volume and brightness, drawn: ui/hud.js and ui/hud.css without a browser. app/src/hud.rs decides when it comes and goes;
//! this file draws it, and moves the level when the slider is pulled. Its window is there only while it is used (`Lent`).
use serde_json::json;
use std::{sync::Mutex, time::{Duration, Instant}};
use tauri::{AppHandle, Manager};
use vt_draw::{render, Align, Canvas, Colour, Face, Font, Image, Input, Look2, Name, Role, Sheet, R};
use vt_win::Rect;

use crate::{backdrop, commands, hud::Hud, state::{lock, AppState}};

#[path = "small/asked.rs"]
pub mod asked;
#[path = "small/glass.rs"]
#[allow(dead_code)] // the menus of the bar, the dock and the desktop use the rest of it
pub mod glass;
#[path = "small/lent.rs"]
pub mod lent;
#[path = "small/moves.rs"]
pub mod moves;
#[path = "small/spoken.rs"]
pub mod spoken;

use asked::Forced;
use glass::{Ground, Pane, Sort, Wish};
use lent::Lent;
use moves::{Move, EASE, EVEN, USUAL};

/// app/src/hud.rs starts this part: it has the switch of the settings.
pub fn start(_app: &AppHandle) {}

const RADIUS: f32 = 32.;
/// A trace of grey: a light sheet can be seen over a white window, a dark one over a black one.
const SORT: Sort = Sort { bare: false, cover: 0., cap: 0., trace: (0.1, 0.08) };
/// The sheet in its window, css px, as in ui/hud.css.
const SHEET: R = R::new(30., 16., 290., 64.);
/// From the corner of the sheet: the sign, and the slider with all of its height, which takes the mouse.
const SIGN: (f32, f32) = (17., 20.);
const BAR: R = R::new(58., 12., 212., 40.);
/// Pieces of the bar; from one to the next, and the slit between two.
const PIECES: usize = 16;
const PIECE: f32 = 12.67;
const SLIT: f32 = 1.1;

// ---------- what it shows ----------
/// The slider of ui/panel/parts.js. `held`: the button is down. `over`: the pointer is on it.
#[derive(Clone, Copy, Default)]
struct Bar { held: bool, over: bool }

struct Volume {
    pane: Pane, ground: Option<Ground>, forced: Option<Forced>, still: bool,
    /// Where the sheet is in its window, on whole pixels, and the scale.
    at: R, scale: f32,
    /// What stands on it, also while it goes; and whether it is wanted.
    now: Option<Hud>, open: bool, last: u64, named: String, bar: Bar,
    /// How much of it is there (opacity), how far it has come to its place, and how thick the bar is.
    seen: Move, come: Move, thick: Move,
    /// The horn with the gap for the line through it, in this colour.
    horn: Option<(Colour, Image)>,
}

/// The sign of the volume by its number of waves; None: it is off.
fn waves(h: &Hud) -> Option<usize> {
    if h.muted || h.device.is_empty() { None } else { Some(match h.level { 0 => 0, 1..34 => 1, 34..67 => 2, _ => 3 }) }
}
fn bright(h: &Hud) -> bool { h.kind == "brightness" }
fn silent(h: &Hud) -> bool { !bright(h) && h.device.is_empty() }

/// What a screen reader hears. The name of the device is not shown, as on the Mac, but said: at the opening, and when it is another one.
fn said(h: &Hud, named: &mut String) -> String {
    let device = if silent(h) { "" } else if h.device.is_empty() { "Display" } else { &h.device };
    let news = if device != named { format!(", {device}") } else { String::new() };
    *named = device.into();
    if silent(h) { return "No sound output".into(); }
    let what = if bright(h) { "Brightness" } else { "Volume" };
    if h.muted { format!("Muted{news}") } else { format!("{what} {}%{news}", h.level) }
}

impl Volume {
    /// The slider, as the page called it. What changes is said by `said`.
    fn names(&self) -> Vec<Name> {
        let mut out = vec![Name::window(Role::Group, "Volume")];
        let Some(h) = self.now.as_ref().filter(|_| self.open) else { return out };
        let what = if bright(h) { "Brightness" } else { "Volume" };
        out[0].text = what.into();
        out.push(if silent(h) { Name::new(2, Role::Text, SHEET, "No sound output") } else {
            let (device, value) = (if h.device.is_empty() { "Display" } else { &h.device }, if h.muted { format!("Muted, {}%", h.level) } else { format!("{}%", h.level) });
            Name::new(1, Role::Slider, R { w: self.line(), ..BAR.moved(SHEET.x, SHEET.y) }, format!("{what}, {device}")).at(h.level as f32 / 100., value)
        });
        out
    }
    fn new() -> Volume {
        Volume {
            pane: Pane { glass: None, tint: glass::solve(&[], &Wish { dark: Some(true), skin: crate::settings::Skin::Solid, usual: true, amount: 0.5 }, &SORT) }, ground: None, forced: None, still: false,
            at: SHEET, scale: 1., now: None, open: false, last: 0, named: String::new(), bar: Bar::default(), seen: Move::at(0.), come: Move::at(0.), thick: Move::at(4.), horn: None,
        }
    }
    fn ms(&self, ms: f64) -> f64 { if self.still { 0. } else { ms } }
    /// A new opening: as if the page were loaded.
    fn open(&mut self, o: Open) {
        (self.pane, self.ground, self.forced, self.still, self.at, self.scale) = (o.pane, o.ground, o.forced, o.still, o.at, o.scale);
        (self.bar, self.seen, self.come, self.thick, self.horn, self.open) = (Bar::default(), Move::at(0.), Move::at(0.), Move::at(4.), None, false);
    }
    /// None: it goes. What to say.
    fn say(&mut self, h: Option<Hud>, now: f64) -> String {
        let Some(mut h) = h else {
            (self.open, self.named) = (false, String::new());
            self.come_or_go(false, now);
            return String::new();
        };
        if h.v <= self.last { return String::new(); }
        self.last = h.v;
        // The hand knows better than the app.
        if let Some(was) = self.now.as_ref().filter(|_| self.bar.held) { h.level = was.level; }
        let said = said(&h, &mut self.named);
        (self.now, self.open) = (Some(h), true);
        self.come_or_go(true, now);
        said
    }
    fn come_or_go(&mut self, on: bool, now: f64) {
        let (to, ms) = (if on { 1. } else { 0. }, self.ms(if on { 160. } else { 260. }));
        self.seen.go(to, now, ms, EVEN);
        self.come.go(to, now, ms, EASE);
        if !on { self.bar = Bar::default(); }
    }
    fn dress(&mut self, w: &Wish) {
        self.forced = Forced::now();
        self.pane = glass::pane(self.ground.as_ref(), self.at.w, self.at.h, RADIUS, self.scale, &SORT, w);
        self.horn = None;
    }
    /// Gives the level that has to be set, and whether the button is still down.
    fn feel(&mut self, i: Input, now: f64) -> Option<(u32, bool)> {
        let open = self.open;
        let line = self.line();
        let left = SHEET.x + BAR.x;
        let at = |x: f32| ((x - left) / line * 100.).round().clamp(0., 100.) as u32;
        let place = BAR.moved(SHEET.x, SHEET.y);
        let on = |x: f32, y: f32| place.has(x, y);
        let h = self.now.as_mut().filter(|h| open && !silent(h))?;
        let was = h.level;
        let mut told = None;
        match i {
            Input::Move { x, y } => { self.bar.over = on(x, y); if self.bar.held { h.level = at(x); told = Some((h.level, true)); } }
            Input::Down { x, y, button: 0, .. } if on(x, y) => { self.bar.held = true; h.level = at(x); told = Some((h.level, true)); }
            Input::Up { x, y, button: 0 } if self.bar.held => { self.bar = Bar { held: false, over: on(x, y) }; return self.thicken(Some((was, false)), now); }
            Input::Lost if self.bar.held => { self.bar.held = false; return self.thicken(Some((was, false)), now); }
            Input::Leave => self.bar.over = false,
            Input::Wheel { x, y, by } if on(x, y) && by != 0. => {
                h.level = if by > 0. { h.level.saturating_sub(2) } else { (h.level + 2).min(100) };
                told = Some((h.level, self.bar.held));
            }
            _ => {}
        }
        let told = told.filter(|t| t.0 != was);
        self.thicken(told, now)
    }
    /// No knob, as on the Mac: under the pointer the bar gets thicker.
    fn thicken<T>(&mut self, told: T, now: f64) -> T {
        let ms = self.ms(140.);
        self.thick.go(if self.bar.held || self.bar.over { 6. } else { 4. }, now, ms, USUAL);
        told
    }
    /// The change did not come: back to what it really is.
    fn real(&mut self, r: Real) {
        let (open, held) = (self.open, self.bar.held);
        let Some(h) = self.now.as_mut().filter(|h| open && h.kind == r.kind) else { return };
        h.muted = r.muted;
        if let Some(d) = r.device { h.device = d; }
        if let Some(l) = r.level.filter(|_| !held) { h.level = l; }
    }

    // ---------- drawing ----------
    /// Whole pixels of the screen, or some slits would be wider than others.
    fn px(&self, v: f32) -> f32 { (v * self.scale).round().max(1.) / self.scale }
    fn line(&self) -> f32 { PIECES as f32 * self.px(PIECE) - self.px(SLIT) }

    fn draw(&self, c: &mut Canvas, now: f64) -> bool {
        let (seen, come) = (self.seen.now(now), self.come.now(now));
        let runs = self.seen.runs(now) || self.come.runs(now) || self.thick.runs(now);
        if seen <= 0. { return runs; }
        c.save();
        if seen < 1. { c.fade(c.part(), seen); }
        if come < 1. {
            let (x, y) = self.at.mid();
            c.translate(0., -4. * (1. - come));
            c.zoom(0.985 + 0.015 * come, x, y);
        }
        match self.forced { Some(f) => framed(c, self.at, RADIUS, &f), None => glass::lay(c, self.at, RADIUS, &self.pane) }
        if let Some(h) = self.now.clone() { self.inside(c, &h, self.thick.now(now)); }
        c.restore();
        runs
    }
    fn ink(&self) -> Colour { self.forced.map_or(self.pane.ink(), |f| f.text) }
    /// What cannot be made while something else is being drawn.
    fn prepare(&mut self) {
        let ink = self.ink();
        if self.now.as_ref().is_some_and(|h| !bright(h) && waves(h).is_none()) && self.horn.as_ref().is_none_or(|(c, _)| *c != ink) { self.horn = Some((ink, cut_horn(ink, self.scale))); }
    }
    fn inside(&self, c: &mut Canvas, h: &Hud, thick: f32) {
        let ink = self.ink();
        // The frame of a contrast theme takes its place from what is in the sheet.
        let edge = if self.forced.is_some() { hair(self.scale) } else { 0. };
        let (x, y) = (SHEET.x + SIGN.0 + edge, SHEET.y + SIGN.1);
        if bright(h) { c.symbol(if h.level < 50 { "sunlow" } else { "sun" }, 27., x + 14.5, y + 12., ink); } else { self.speaker(c, h, x + 1., y, ink); }
        let bar = BAR.moved(SHEET.x + edge, SHEET.y);
        if silent(h) { c.text("No sound output", &Font::new(13., 600), R::new(bar.x, bar.y + 12., bar.w, 16.), ink, Align::Left); return; }
        let whole = R::new(bar.x, bar.y + (bar.h - thick) / 2., self.line(), thick);
        let level = if h.muted { 0. } else { whole.w * h.level as f32 / 100. };
        c.save();
        c.crisp(true);
        let round = if self.thick.goal() > 4. { 3. } else { 2. };
        if let Some(f) = self.forced {
            c.stroke_out(whole, round, 1., f.text);
            c.fill(whole, round, f.canvas);
            c.fill(R { w: level, ..whole }, 0., f.highlight);
        } else {
            c.clip(whole, round);
            let (piece, slit) = (self.px(PIECE), self.px(SLIT));
            for i in 0..PIECES {
                let p = R::new(whole.x + i as f32 * piece, whole.y, piece - slit, thick);
                c.fill(p, 0., ink.a(0.2));
                let lit = (whole.x + level - p.x).min(p.w);
                if lit > 0. { c.fill(R { w: lit, ..p }, 0., ink); }
            }
        }
        c.restore();
    }
    /// Our own speaker, in lines: the number of waves says how loud it is, and its horn never moves.
    fn speaker(&self, c: &mut Canvas, h: &Hud, x: f32, y: f32, ink: Colour) {
        const WAVES: [&str; 3] = ["M18.6 8.4a6 6 0 0 1 0 7.2", "M22.6 5.4a10.5 10.5 0 0 1 0 13.2", "M26.6 2.6a15 15 0 0 1 0 18.8"];
        let r = R::new(x, y, 34., 24.);
        match waves(h) {
            Some(n) => {
                c.svg_line(HORN, 34., 24., r, 2., ink);
                for w in &WAVES[..n] { c.svg_line(w, 34., 24., r, 2., ink); }
            }
            None => {
                if let Some((_, i)) = &self.horn { c.image(i, R::new(x - 2., y - 2., i.w() as f32 / self.scale, i.h() as f32 / self.scale), 1.); }
                c.svg_line("M1.2 2.4 19.6 21.6", 34., 24., r, 2., ink);
            }
        }
    }
}
const HORN: &str = "M1 9.4q0-1.2 1.2-1.2h3.6l6.4-5.6q1.5-1.2 1.5.6v17.6q0 1.8-1.5.6l-6.4-5.6h-3.6q-1.2 0-1.2-1.2z";
/// The horn without a stripe 6.4 wide along the line that goes through it. Two css px of room on every side.
fn cut_horn(ink: Colour, scale: f32) -> Image {
    let i = render(20., 28., scale, |c| c.svg_line(HORN, 34., 24., R::new(2., 2., 34., 24.), 2., ink));
    let (a, b) = ((1.2 + 2., 2.4 + 2.), (19.6 + 2., 21.6 + 2.));
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let long = f32::hypot(dx, dy);
    let mut bits = i.bits().to_vec();
    for (n, p) in bits.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (((n as u32 % i.w()) as f32 + 0.5) / scale - a.0, ((n as u32 / i.w()) as f32 + 0.5) / scale - a.1);
        let (along, off) = ((x * dx + y * dy) / long, ((x * dy - y * dx) / long).abs());
        let inside = |v: f32| (v * scale + 0.5).clamp(0., 1.);
        let left = 1. - inside(3.2 - off) * inside(along) * inside(long - along);
        for v in p { *v = (*v as f32 * left + 0.5) as u8; }
    }
    Image::from_bgra(i.w(), i.h(), bits)
}
/// The sheet in a contrast theme: the ground of a window and a line, no shade.
pub fn framed(c: &mut Canvas, r: R, radius: f32, f: &Forced) {
    c.save();
    c.crisp(true);
    c.fill(r, radius, f.canvas);
    c.stroke(r, radius, hair(c.scale()), f.border);
    c.restore();
}
/// `border: 1px` in css px: the browser makes it whole pixels of the screen, never more than asked for.
pub fn hair(scale: f32) -> f32 { scale.floor().max(1.) / scale }
/// A place in a window on whole pixels of the screen, physical px, as the browser rounds it.
pub fn snapped(r: R, window: Rect, k: f64) -> Rect {
    let near = |v: f32| (v as f64 * k + 0.5).floor() as i32;
    let (x, y) = (near(r.x), near(r.y));
    Rect { x: window.x + x, y: window.y + y, w: near(r.right()) - x, h: near(r.bottom()) - y }
}

// ---------- its window ----------
pub struct Open { pane: Pane, ground: Option<Ground>, forced: Option<Forced>, still: bool, at: R, scale: f32 }
/// What it really is when a change did not come. None: as it is shown.
#[derive(Debug, PartialEq)]
pub struct Real { kind: &'static str, level: Option<u32>, muted: bool, device: Option<String> }
/// Warm: draw once for nobody, at this scale. The shade alone takes some ms the first time, and the screen is just being copied elsewhere.
pub enum Msg { Warm(f32), Open(Box<Open>), Say(Option<Hud>), Dress(Wish), Real(Real) }

static WINDOW: Lent<Msg> = Lent::new("hud");
const LOOK: Look2 = Look2 { title: "Mac_into_pc volume", topmost: true, through: false, focusable: false, class: "MacIntoPcVolume" };

struct Drawn { v: Volume, app: AppHandle }
impl Face for Drawn {
    type Msg = Msg;
    fn paint(&mut self, c: &mut Canvas, now: f64) -> bool { self.v.draw(c, now) }
    fn names(&self) -> Vec<Name> { self.v.names() }
    fn input(&mut self, i: Input, s: &Sheet<Msg>) {
        let was = self.v.thick.goal();
        let told = self.v.feel(i, vt_draw::now());
        if told.is_none() && was == self.v.thick.goal() { return; }
        s.redraw();
        let (Some((level, held)), Some(h)) = (told, &self.v.now) else { return };
        pull(&self.app, h.kind, level, held);
        spoken::say(s.hwnd(), &said(h, &mut self.v.named));
    }
    fn told(&mut self, m: Msg, s: &Sheet<Msg>) {
        match m {
            Msg::Warm(k) => { render(SHEET.right() + 30., SHEET.bottom() + 44., k, |c| glass::lay(c, SHEET, RADIUS, &self.v.pane)); return; }
            Msg::Open(o) => self.v.open(*o),
            Msg::Say(h) => spoken::say(s.hwnd(), &self.v.say(h, vt_draw::now())),
            Msg::Dress(w) => self.v.dress(&w),
            Msg::Real(r) => self.v.real(r),
        }
        self.v.prepare();
        s.redraw();
    }
}

/// Shows the sheet, still without anything on it: that comes with `tell`. `look`: what its glass sees, `window`: the sheet with the room for
/// its shadow; both on the screen. From a worker thread.
pub fn show(app: &AppHandle, look: Rect, window: Rect, k: f64) -> Result<(), String> {
    let (ours, wish) = (app.clone(), Wish::of(app));
    let ((at, ground, pane), s) = std::thread::scope(|t| {
        let behind = t.spawn(|| {
            let (at, g) = ground(app, "hud", look, snapped(SHEET, window, k), window, k, &wish);
            let pane = glass::pane(g.as_ref(), at.w, at.h, RADIUS, k as f32, &SORT, &wish);
            (at, g, pane)
        });
        let s = WINDOW.take(|| vt_draw::open(LOOK, move |_| Drawn { v: Volume::new(), app: ours }));
        if let Ok(s) = &s { s.send(Msg::Warm(k as f32)); }
        behind.join().map(|b| (b, s)).map_err(|_| "What lies behind the sheet could not be read.".to_string())
    })?;
    let s = s?;
    s.send(Msg::Open(Box::new(Open { pane, ground, forced: Forced::now(), still: asked::still(), at, scale: k as f32 })));
    s.place(window.x, window.y, window.w, window.h);
    WINDOW.show();
    Ok(())
}
/// Where a sheet is in its window, css px, and what lies behind it.
pub fn ground(app: &AppHandle, label: &str, look: Rect, sheet: Rect, window: Rect, k: f64, wish: &Wish) -> (R, Option<Ground>) {
    let css = |n: i32| (n as f64 / k) as f32;
    let at = R::new(css(sheet.x - window.x), css(sheet.y - window.y), css(sheet.w), css(sheet.h));
    if wish.skin == crate::settings::Skin::Solid { return (at, None); }
    let shot = backdrop::take(app, label, look, window, k);
    let g = shot.and_then(|g| Ground::of(app, &g, at.x as f64, at.y as f64));
    backdrop::drop_shot(app, label);
    (at, g)
}
/// What stands on it. None: it fades.
pub fn tell(h: Option<&Hud>) { WINDOW.tell(Msg::Say(h.cloned())); }
/// The settings or the light of the desktop have changed. Whoever tells it may hold the settings: they are read on a thread of its own.
pub fn dress(app: &AppHandle) {
    if WINDOW.there().is_none() { return; }
    let app = app.clone();
    crate::background::aside(move || WINDOW.tell(Msg::Dress(Wish::of(&app))));
}
pub fn hide() { WINDOW.hide(); }

// ---------- the pulling ----------
/// The newest level that waits to be set, and whether somebody is at it: one change after the other, and none too soon after the last.
struct Pull { next: Option<(&'static str, u32, bool)>, busy: bool }
static PULL: Mutex<Pull> = Mutex::new(Pull { next: None, busy: false });
const APART: Duration = Duration::from_millis(60);

fn pull(app: &AppHandle, kind: &'static str, level: u32, held: bool) {
    let app = app.clone();
    pull_with(&PULL, (kind, level, held), move |kind, level, held| {
        let done = commands::set_from(&app, "hud", kind, &json!(level));
        if let Some(r) = done.err().and_then(|e| broken(&app, kind, held, &e)) { WINDOW.tell(Msg::Real(r)); }
    });
}
fn pull_with(line: &'static Mutex<Pull>, next: (&'static str, u32, bool), set: impl Fn(&'static str, u32, bool) + Send + 'static) {
    { let mut p = lock(line); p.next = Some(next); if std::mem::replace(&mut p.busy, true) { return; } }
    let work = move || loop {
        let next = { let mut p = lock(line); p.busy = p.next.is_some(); p.next.take() };
        let Some((kind, level, held)) = next else { return };
        let t = Instant::now();
        crate::background::guard(|| set(kind, level, held));
        std::thread::sleep(APART.saturating_sub(t.elapsed()));
    };
    if std::thread::Builder::new().spawn(work).is_err() { lock(line).busy = false; }
}
/// The end of a pull tries once more and decides; until then a level that did not come is not worth a word.
fn broken(app: &AppHandle, kind: &'static str, held: bool, why: &str) -> Option<Real> {
    if held { return None; }
    if kind == "volume" && why.starts_with("No sound output") { return Some(Real { kind, level: None, muted: false, device: Some(String::new()) }); }
    let known = lock(&app.state::<AppState>().status).clone();
    let s = known.unwrap_or_else(vt_system::status);
    Some(if kind == "volume" {
        let v = s.volume;
        Real { kind, level: Some(v.as_ref().map_or(0, |v| v.level.into())), muted: v.as_ref().is_some_and(|v| v.muted), device: Some(v.map_or(String::new(), |v| v.device)) }
    } else {
        Real { kind, level: s.brightness.map(u32::from), muted: false, device: None }
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::settings::Skin;
    use serde_json::Value;
    use std::sync::mpsc::channel;

    fn hud(v: u64, level: u32) -> Hud { Hud { v, kind: "volume", level, muted: false, device: "Speakers".into(), glass: None } }
    fn down(x: f32, y: f32) -> Input { Input::Down { x, y, button: 0, double: false, ctrl: false, shift: false } }
    /// There since long, at a scale of 1.5: the bar begins at 88 and is 201.33 long.
    fn there(level: u32) -> Volume {
        let mut v = Volume { scale: 1.5, ..Volume::new() };
        v.say(Some(hud(1, level)), 0.);
        v
    }

    #[test]
    fn the_sign_says_how_loud_it_is() {
        let of = |level, muted, device: &str| waves(&Hud { muted, device: device.into(), ..hud(1, level) });
        assert_eq!([0, 1, 33, 34, 66, 67, 100].map(|l| of(l, false, "x")), [Some(0), Some(1), Some(1), Some(2), Some(2), Some(3), Some(3)]);
        assert_eq!((of(50, true, "x"), of(50, false, "")), (None, None));
    }

    #[test]
    fn what_a_screen_reader_hears() {
        let mut named = String::new();
        assert_eq!(said(&hud(1, 40), &mut named), "Volume 40%, Speakers");
        assert_eq!(said(&hud(2, 42), &mut named), "Volume 42%", "the device once");
        assert_eq!(said(&Hud { muted: true, device: "Headphones".into(), ..hud(3, 42) }, &mut named), "Muted, Headphones");
        assert_eq!(said(&Hud { device: String::new(), ..hud(4, 0) }, &mut named), "No sound output");
        assert_eq!(said(&Hud { kind: "brightness", device: String::new(), ..hud(5, 70) }, &mut named), "Brightness 70%, Display");
    }

    #[test]
    fn a_screen_reader_reads_the_slider_and_pulls_it() {
        let mut v = there(40);
        let n = v.names().remove(1);
        assert_eq!((n.role, n.text.as_str(), n.value.as_str(), n.at), (Role::Slider, "Volume, Speakers", "40%", Some(0.4)));
        // The kit clicks where the wanted level lies on it.
        for level in [0, 33, 75, 100] {
            assert_eq!(v.feel(down((n.r.x + n.r.w * level as f32 / 100.).min(n.r.right() - 0.1), n.r.mid().1), 1000.), Some((level, true)));
            v.feel(Input::Up { x: 0., y: 0., button: 0 }, 1010.);
        }
        v.say(Some(Hud { muted: true, ..hud(9, 40) }), 1020.);
        assert_eq!(v.names()[1].value, "Muted, 40%");
        v.say(Some(Hud { device: String::new(), ..hud(10, 40) }), 1030.);
        assert_eq!((v.names()[1].role, v.names()[1].text.as_str()), (Role::Text, "No sound output"));
        v.say(None, 1040.);
        assert_eq!(v.names().len(), 1, "it goes");
    }

    #[test]
    fn pulling_sets_the_level_and_the_hand_knows_better() {
        let mut v = there(40);
        assert_eq!(v.feel(down(60., 48.), 1000.), None, "on the sign");
        assert_eq!(v.feel(down(88. + 100.67, 30.), 1000.), Some((50, true)), "all of its height takes the mouse");
        assert_eq!(v.feel(Input::Move { x: 88. + 100.7, y: 48. }, 1010.), None, "the same level is not sent twice");
        assert_eq!(v.feel(Input::Move { x: 500., y: 900. }, 1020.), Some((100, true)), "away from it with the button down");
        v.say(Some(hud(2, 12)), 1030.);
        assert_eq!(v.now.as_ref().map(|h| h.level), Some(100), "what the app says meanwhile does not pull it back");
        assert_eq!(v.feel(Input::Move { x: 0., y: 0. }, 1040.), Some((0, true)));
        assert_eq!(v.feel(Input::Up { x: 0., y: 0., button: 0 }, 1050.), Some((0, false)), "the end is always sent, and decides");
        assert_eq!((v.feel(Input::Move { x: 150., y: 48. }, 1060.), v.bar.held, v.bar.over), (None, false, true));
        v.feel(down(150., 48.), 1070.);
        assert!(v.feel(Input::Lost, 1080.).is_some_and(|t| !t.1) && !v.bar.held);
    }

    #[test]
    fn the_wheel_goes_in_steps_of_two() {
        let mut v = there(41);
        let wheel = |by| Input::Wheel { x: 150., y: 48., by };
        assert_eq!((v.feel(wheel(1.), 0.), v.feel(wheel(-0.2), 0.), v.feel(wheel(-1.), 0.)), (Some((39, false)), Some((41, false)), Some((43, false))));
        assert_eq!(v.feel(Input::Wheel { x: 40., y: 20., by: 1. }, 0.), None);
        let mut v = there(1);
        assert_eq!((v.feel(wheel(3.), 0.), v.feel(wheel(3.), 0.)), (Some((0, false)), None));
    }

    #[test]
    fn nothing_can_be_pulled_without_an_output_or_while_it_goes() {
        let mut v = there(40);
        v.say(None, 10.);
        assert_eq!(v.feel(down(150., 48.), 20.), None);
        assert_eq!(v.now.as_ref().map(|h| h.level), Some(40), "it fades with what stood on it");
        let mut v = there(40);
        v.say(Some(Hud { device: String::new(), ..hud(2, 0) }), 10.);
        assert_eq!(v.feel(down(150., 48.), 20.), None);
    }

    #[test]
    fn it_comes_in_160_ms_and_goes_in_260_and_the_bar_gets_thicker_in_140() {
        let mut v = there(40);
        assert!((v.seen.now(80.) - 0.5).abs() < 0.01 && v.come.now(80.) > 0.9 && v.seen.now(160.) == 1. && !v.seen.runs(160.));
        assert_eq!(v.say(Some(hud(1, 90)), 200.), "", "heard already");
        v.say(None, 1000.);
        assert!((v.seen.now(1130.) - 0.5).abs() < 0.01 && v.seen.now(1260.) == 0.);
        v.say(Some(hud(2, 42)), 1130.);
        assert!(v.seen.now(1130.) > 0.49, "back from where it is");
        v.feel(Input::Move { x: 150., y: 48. }, 2000.);
        assert_eq!((v.thick.now(2000.), v.thick.now(2140.), v.thick.runs(2100.)), (4., 6., true));
        v.feel(Input::Leave, 2200.);
        assert_eq!(v.thick.now(2340.), 4.);
        let mut calm = Volume { still: true, ..Volume::new() };
        calm.say(Some(hud(1, 40)), 5.);
        assert!(calm.seen.now(5.) == 1. && !calm.seen.runs(5.), "no animations in Windows");
    }

    #[test]
    fn a_level_that_did_not_come_goes_back() {
        let mut v = there(40);
        v.feel(down(150., 48.), 0.);
        v.real(Real { kind: "volume", level: Some(12), muted: true, device: Some("Headphones".into()) });
        assert_ne!(v.now.as_ref().map(|h| h.level), Some(12), "while it is held the hand counts");
        v.feel(Input::Up { x: 150., y: 48., button: 0 }, 0.);
        v.real(Real { kind: "volume", level: Some(12), muted: true, device: Some("Headphones".into()) });
        assert!(v.now.as_ref().is_some_and(|h| (h.level, h.muted, h.device.as_str()) == (12, true, "Headphones")));
        v.real(Real { kind: "brightness", level: Some(77), muted: false, device: None });
        assert_eq!(v.now.as_ref().map(|h| h.level), Some(12), "of another thing");
        v.real(Real { kind: "volume", level: None, muted: false, device: Some(String::new()) });
        assert!(v.now.as_ref().is_some_and(silent));
    }

    #[test]
    fn of_all_that_wait_only_the_newest_is_set_and_the_last_always() {
        static LINE: Mutex<Pull> = Mutex::new(Pull { next: None, busy: false });
        let (tx, rx) = channel();
        let begun = Instant::now();
        for i in 0..=50 {
            let tx = tx.clone();
            pull_with(&LINE, ("volume", i, i < 50), move |_, level, held| { if level == 0 { std::thread::sleep(Duration::from_millis(50)); } let _ = tx.send((level, held, begun.elapsed())); if level == 50 { panic!("a test") } });
        }
        let first = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let mut last = first;
        while last.0 != 50 { let next = rx.recv_timeout(Duration::from_secs(5)).unwrap(); assert!(next.2 - last.2 >= Duration::from_millis(9), "{:?}", next.2 - last.2); last = next; }
        assert_eq!((last.0, last.1), (50, false));
        let t = Instant::now();
        while lock(&LINE).busy { assert!(t.elapsed() < Duration::from_secs(5), "a fault jams it"); std::thread::sleep(Duration::from_millis(5)); }
        assert!(rx.try_recv().is_err());
    }

    /// The colours that a browser has for a contrast theme.
    pub const BROWSER: Forced = Forced { canvas: Colour::WHITE, text: Colour::BLACK, border: Colour::BLACK, highlight: Colour::hex(0x37006e) };
    /// A picture of ours over the one that has all but the sheet.
    pub fn over(bare: &str, ours: &Image, to: &str) {
        let mut b = image::open(bare).unwrap().to_rgb8();
        assert_eq!(b.dimensions(), (ours.w(), ours.h()));
        for (p, q) in b.pixels_mut().zip(ours.bits().as_chunks::<4>().0.iter()) { for (c, i) in [(0, 2), (1, 1), (2, 0)] { p.0[c] = (q[i] as f32 + p.0[c] as f32 * (255 - q[3]) as f32 / 255. + 0.5) as u8; } }
        b.save(to).unwrap();
    }
    pub struct Case { pub name: String, pub w: f32, pub h: f32, pub scale: f32, pub forced: Option<Forced>, pub wish: Wish, q: Vec<(String, String)> }
    impl Case {
        /// The cases of SMALL/<list>.json: what the pages were asked for.
        pub fn all(dir: &str, list: &str) -> Vec<Case> {
            let all: Vec<Value> = serde_json::from_slice(&std::fs::read(format!("{dir}/{list}.json")).unwrap()).unwrap();
            all.iter().map(|c| {
                let q: Vec<(String, String)> = c["page"].as_str().unwrap().split_once('?').unwrap().1.split('&').map(|p| p.split_once('=').map_or((p.into(), String::new()), |(a, b)| (a.into(), b.into()))).collect();
                let get = |k: &str| q.iter().find(|p| p.0 == k).map(|p| p.1.as_str());
                let forced = c["media"].is_string().then_some(BROWSER);
                let wish = Wish {
                    dark: match get("theme") { Some("auto") => None, Some("light") => Some(false), _ => Some(true) },
                    skin: match get("skin") { _ if forced.is_some() => Skin::Solid, Some("solid") => Skin::Solid, Some("smoke") => Skin::Smoke, _ => Skin::Glass }, usual: true, amount: 0.5,
                };
                Case { name: c["name"].as_str().unwrap().into(), w: c["w"].as_f64().unwrap() as f32, h: c["h"].as_f64().unwrap() as f32, scale: c["scale"].as_f64().unwrap_or(1.5) as f32, forced, wish, q }
            }).collect()
        }
        pub fn has(&self, k: &str) -> bool { self.get(k).is_some() }
        pub fn get(&self, k: &str) -> Option<&str> { self.q.iter().find(|p| p.0 == k).map(|p| p.1.as_str()) }
        /// What the page had behind its sheet, for one that lies at x, y in the window.
        pub fn ground(&self, dir: &str, x: f32, y: f32) -> Option<Ground> {
            let i = Image::decode(&std::fs::read(format!("{dir}/{}-glass.png", self.name)).ok()?)?;
            Ground::from_image(&i, R::new(-48. - x, -48. - y, self.w + 96., self.h + 96.)).filter(|_| self.wish.skin != Skin::Solid)
        }
    }

    /// SMALL: the folder with hud.json and the pictures of shots.mjs in out/hud. See NOTES.md of "small".
    #[test]
    #[ignore = "writes pictures"]
    fn beside_the_page() {
        let dir = std::env::var("SMALL").expect("SMALL");
        let out = format!("{dir}/out/hud");
        for c in Case::all(&dir, "hud") {
            let at = snapped(SHEET, Rect { x: 0, y: 0, w: 0, h: 0 }, c.scale as f64);
            let css = |v: i32| v as f32 / c.scale;
            let at = R::new(css(at.x), css(at.y), css(at.w), css(at.h));
            let ground = c.ground(&out, at.x, at.y);
            let mut v = Volume { forced: c.forced, still: true, at, scale: c.scale, pane: glass::pane(ground.as_ref(), at.w, at.h, RADIUS, c.scale, &SORT, &c.wish), ground, ..Volume::new() };
            let kind = if c.get("kind") == Some("brightness") { "brightness" } else { "volume" };
            let level = c.get("level").map_or(40, |l| l.parse().unwrap());
            v.say(Some(Hud { v: 1, kind, level, muted: c.has("muted"), device: if c.has("none") { String::new() } else { "Speakers".into() }, glass: None }), 0.);
            v.prepare();
            if c.name == "held" { v.bar.held = true; v.thicken((), 0.); }
            let t = Instant::now();
            let i = render(c.w, c.h, c.scale, |p| { v.draw(p, 1000.); });
            println!("{} {:.1} ms, tint {:.2} {:?}", c.name, t.elapsed().as_secs_f64() * 1000., v.pane.tint.alpha, v.pane.tint.colour);
            over(&format!("{out}/{}-bare.png", c.name), &i, &format!("{out}/{}-ours.png", c.name));
        }
    }
}
