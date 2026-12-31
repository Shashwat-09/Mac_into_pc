//! What the bar shows, how it is laid out, and how it is drawn: ui/menubar.html, menubar.css and the drawing half of menubar.js. No window in here,
//! so that tests can draw it.
use super::{fit::{self, Part, Plan, Want, BAR, PAD}, lists::{self, View}, tone::{self, Shade, Spot, Strip, Wear}, words::{self, Sky}};
use crate::native::hud::{asked::Forced, moves::{Move, EASE}};
use serde::Deserialize;
use vt_draw::{render, Align, Canvas, Colour, Font, Image, R};
use vt_system::{Battery, Hardware, Wifi};
use vt_win::{tray::TrayIcon, WindowInfo};

/// The letter-spacing of the bar, which all its texts have, also the smaller ones.
const SPACED: f32 = -0.012 * 13.;
const WORDS: Font = Font { spacing: SPACED, ..Font::new(13., 500) };
const NAME: Font = Font { spacing: SPACED, ..Font::new(13., 700) };
const CLOCK: Font = WORDS.tabular();
const SMALL: Font = Font { spacing: SPACED, ..Font::new(12., 500) };
const FIGURES: Font = SMALL.tabular();
const BOLD: Font = Font { spacing: SPACED, ..Font::new(12., 600) }.tabular();
const NOTE: Font = SMALL.line(15.);
/// Css px around an item that its shadow may reach.
pub const SHADE: f32 = 16.;
/// Css px around the battery in the picture of its light.
const ROOM: f32 = 8.;
/// Transitions of colour.
const FADE: f64 = 140.;

/// The settings that the bar follows, as `settings-changed` brings them.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Set {
    pub theme: String, pub skin: String, pub clock24: bool, pub clock_seconds: bool, pub tray: bool, pub bar_numbers: bool, pub bar_weather: bool, pub bar_percent: bool,
    pub weather_place: Option<serde_json::Value>, pub fahrenheit: bool, pub control_style: String, pub app_menus: bool, pub welcomed: bool, pub glass_amount: f32,
    pub icon_style: String, pub icon_pack: String, pub icon_tiles: bool, pub icon_custom: serde_json::Value, pub accent: String,
}
impl Set {
    /// The logo is another one when something of this changes.
    pub fn icons(&self) -> impl PartialEq + '_ { (&self.icon_style, &self.icon_pack, self.icon_tiles, &self.icon_custom, (self.icon_style == "tinted").then_some(&self.accent)) }
}
/// `look-changed`, as far as the bar needs it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct Look { pub bar_color: Option<[u8; 3]>, pub dark: bool, pub wallpaper: u32 }
/// `status-changed`, the same. `media`: its hint.
/// `ethernet`: whether a cable is connected.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status { pub wifi: Wifi, pub ethernet: Option<bool>, pub battery: Option<Battery>, pub hardware: Option<Hardware>, pub awake: bool, pub media: Option<String> }
/// The sign at the far left: ours or a picture of the icon pack, or a plain shape that takes the ink of the bar.
pub enum Logo { Picture(Image), Shape(Image) }

/// What a step of the clock changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step { Same, Seconds, Clock, All }

pub struct Drawn {
    pub set: Set, pub look: Look, pub status: Option<Status>, pub sky: Option<Sky>, pub front: Option<WindowInfo>, pub gap: Option<(f64, f64)>,
    pub tray: Vec<TrayIcon>,
    /// Pictures of the tray, by id and number: as signs on dark and on light ground, and as they are.
    pub pictures: Vec<(String, u64, Option<[Image; 3]>)>,
    pub logo: Option<Logo>,
    pub note: Option<String>,
    /// Do Not Disturb is on.
    pub quiet: bool,
    pub clock: String,
    /// Where the seconds stand in it, and how wide they are.
    ticks: Option<(f32, f32)>,
    pub strip: Option<Strip>,
    /// Transparency is off, or a contrast theme is on.
    pub opaque: bool,
    pub forced: Option<Forced>,
    /// No transitions.
    pub still: bool,
    /// The item whose menu or page is open, the one that is pressed, and Search, which opens beside them.
    pub open: Option<Part>, pub pressed: Option<Part>, pub search: bool,
    pub whole: f64, pub high: f64, pub scale: f32,
    pub plan: Plan,
    pub wears: Vec<(Mark, Wear)>,
    pub sides: Option<[Wear; 2]>,
    /// The shape of the battery, and with a strong light around it when it needs that: made before the drawing, for a picture cannot be made meanwhile.
    cell: Option<(Image, Option<Image>)>,
    bg: Fade, inks: [Fade; 2],
}
/// What can have an ink of its own: an item, all tray icons together, and the two halves of the battery.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark { Part(Part), Tray, Percent, Charge }

/// A colour on its way to another.
struct Fade { from: Colour, to: Colour, k: Move }
impl Fade {
    const fn at(c: Colour) -> Fade { Fade { from: c, to: c, k: Move::at(1.) } }
    fn now(&self, t: f64) -> Colour { let k = self.k.now(t); if k >= 1. { self.to } else { self.from.mix(self.to, k) } }
    fn go(&mut self, to: Colour, t: f64, still: bool) {
        if to == self.to { return; }
        self.from = self.now(t);
        self.to = to;
        self.k = Move::at(0.);
        self.k.go(1., t, if still { 0. } else { FADE }, EASE);
    }
}

/// A text as wide as the browser makes its box: to the next 64th of a pixel of the screen.
fn up(w: f32, k: f32) -> f64 { let k = 64. * k as f64; (w as f64 * k - 1e-3).ceil() / k }

impl Drawn {
    pub fn new(set: Set, look: Look) -> Drawn {
        Drawn {
            set, look, status: None, sky: None, front: None, gap: None, tray: vec![], pictures: vec![], logo: None, note: None, quiet: false, clock: String::new(), ticks: None, strip: None, opaque: false, forced: None, still: false,
            open: None, pressed: None, search: false, whole: 0., high: 0., scale: 1., plan: Plan::default(), wears: vec![], sides: None, cell: None, bg: Fade::at(Colour::CLEAR), inks: [Fade::at(Colour::WHITE), Fade::at(Colour::WHITE)],
        }
    }
    /// Writes the clock, and says what has to be drawn.
    pub fn tick(&mut self) -> Step { let now = words::clock(&words::now(), self.set.clock24, self.set.clock_seconds); self.write(now) }
    fn write(&mut self, now: String) -> Step {
        let was = std::mem::replace(&mut self.clock, now);
        if was == self.clock { return Step::Same; }
        // Another day, or one figure more or less: it is wider or narrower now. The figures of the time are all equally wide.
        let date = |s: &str| s.split("  ").next().map(str::len);
        if was.len() != self.clock.len() || was.get(..date(&was).unwrap_or(0)) != self.clock.get(..date(&self.clock).unwrap_or(0)) { return Step::All; }
        match self.seconds() { Some(i) if was.get(..i) == self.clock.get(..i) && was.get(i + 2..) == self.clock.get(i + 2..) => Step::Seconds, _ => Step::Clock }
    }
    /// Where the two figures of the seconds begin in the text.
    fn seconds(&self) -> Option<usize> { self.clock.rfind(':').map(|i| i + 1).filter(|_| self.set.clock_seconds) }
    /// The place of the seconds with the room that their shadow needs.
    pub fn seconds_at(&self) -> Option<R> { let (r, (x, w)) = (self.plan.of(Part::Clock)?, self.ticks?); Some(R::new(r.x + PAD as f32 + x - SHADE, 0., w + 2. * SHADE, BAR)) }
    fn weather(&self) -> Option<&Sky> { self.sky.as_ref().filter(|_| self.set.bar_weather && self.set.weather_place.is_some()) }
    fn numbers(&self) -> Option<&Hardware> { self.status.as_ref()?.hardware.as_ref().filter(|_| self.set.bar_numbers) }
    fn battery(&self) -> Option<&Battery> { self.status.as_ref()?.battery.as_ref() }
    pub fn icons(&self) -> &[TrayIcon] { if self.set.tray { &self.tray } else { &[] } }

    // ---------- where everything stands ----------
    pub fn fit(&mut self) {
        let mut plan = Plan::default();
        let mut ticks = None;
        render(1., 1., self.scale, |c| { plan = self.planned(c); ticks = self.seconds().map(|i| (c.measure(&self.clock[..i], &CLOCK), c.measure("00", &CLOCK))); });
        (self.plan, self.ticks) = (plan, ticks);
        self.tint();
        self.make_cell();
    }
    fn planned(&self, c: &Canvas) -> Plan {
        let k = self.scale;
        let wide = |s: &str, f: &Font| up(c.measure(s, f), k);
        let title = |s: &str, f: &Font| wide(s, f) + 2. * PAD;
        let front = self.front.as_ref();
        let menus = if !self.set.app_menus { vec![] } else {
            [View::File, View::Edit, View::View, View::Go, View::Window, View::Help].into_iter()
                .filter(|v| match v { View::Go => lists::is_finder(front), View::View => !lists::is_settings(front), _ => true }) // there is nothing to look at in another way
                .map(|v| (v, title(v.title(), &WORDS))).collect()
        };
        let want = Want {
            whole: self.whole, app: title(&lists::name_of(front), &NAME), note: self.note.as_deref().map(|n| title(n, &NOTE)), menus, gap: self.gap,
            media: self.status.as_ref().is_some_and(|s| s.media.is_some()),
            numbers: self.numbers().map(|h| 27. + ["CPU ", "RAM "].iter().zip([h.cpu, h.mem_percent]).map(|(n, v)| up(c.measure(n, &FIGURES) + c.measure(&format!("{v}%"), &BOLD), k)).sum::<f64>()),
            weather: self.weather().map(|s| 16. + 17. + 5. + wide(&s.degrees(self.set.fahrenheit), &CLOCK)),
            tray: self.icons().len(), moon: self.quiet, battery: self.battery().is_some(), percent: self.battery().filter(|_| self.set.bar_percent).map(|b| wide(&format!("{}%", b.percent), &FIGURES)),
            wifi: self.status.as_ref().is_some_and(|s| s.wifi.available || s.ethernet == Some(true)), clock: title(&self.clock, &CLOCK),
        };
        fit::plan(&want, |w| {
            let all = c.broken(self.note.as_deref().unwrap_or(""), &NOTE, w as f32, 9);
            all.len() > 2 || all.iter().any(|l| l.1 > w as f32 + 1.)
        })
    }
    /// The two halves of the battery, css px.
    fn halves(&self, r: R) -> (R, R) {
        let charge = R::new(r.right() - 7. - 26. - if self.plan.percent { 0. } else { (r.w - 40.) / 2. }, r.y + 10.5, 26., 13.);
        (R::new(r.x + 7., r.y, (charge.x - 5. - r.x - 7.).max(0.), r.h), charge)
    }

    // ---------- colour ----------
    /// Each side has its own ink, and it may differ within one: tone.rs.
    fn tint(&mut self) {
        let dark = match self.set.theme.as_str() { "dark" => true, "light" => false, _ => self.look.dark };
        let solid = self.set.skin == "solid" || self.opaque;
        let bg = self.look.bar_color.map(|c| c.map(f64::from)).or(solid.then_some(if dark { [30.; 3] } else { [245., 245., 247.] }));
        self.wears.clear();
        let sides = [true, false].map(|left| {
            let (mut marks, mut spots) = (vec![], vec![]);
            for (p, r) in self.plan.parts.iter().filter(|p| p.0.left() == left) {
                let mut add = |m: Mark, r: R, rim: f64| { marks.push(m); spots.push(Spot { x: r.x as f64, w: r.w as f64, rim }); };
                match p {
                    Part::Tray(0) => add(Mark::Tray, R { w: r.w * self.plan.parts.iter().filter(|p| matches!(p.0, Part::Tray(_))).count() as f32, ..*r }, 0.),
                    Part::Tray(_) => {}
                    Part::Battery => { let (a, b) = self.halves(*r); if self.plan.percent { add(Mark::Percent, a, 0.); } add(Mark::Charge, b, 0.); }
                    Part::Note => add(Mark::Part(*p), *r, 0.),
                    _ => add(Mark::Part(*p), *r, 6.),
                }
            }
            let (x, w) = if left { self.plan.left } else { self.plan.right };
            let side = tone::side(left, Spot { x, w, rim: 0. }, &spots, self.whole, self.strip.as_ref(), bg);
            self.wears.extend(marks.into_iter().zip(side.own).filter_map(|(m, w)| Some((m, w?))));
            side.all
        });
        self.sides = Some(sides);
        let t = vt_draw::now();
        self.bg.go(match (bg, &self.forced) { (Some(_), Some(f)) => f.canvas, (Some(c), None) => tone::colour(c), _ => Colour::CLEAR }, t, self.still);
        for (f, s) in self.inks.iter_mut().zip(sides) { f.go(tone::colour(s.ink), t, self.still); }
    }
    fn wear(&self, m: Mark, left: bool, t: f64) -> (Wear, Colour) {
        if let Some((_, w)) = self.wears.iter().find(|w| w.0 == m) { return (*w, self.forced.map_or(tone::colour(w.ink), |f| f.text)); }
        let i = usize::from(!left);
        let w = self.sides.map_or(Wear { ink: tone::WHITE, bright: true, open: Colour::WHITE.a(0.22), shade: Shade::Strong }, |s| s[i]);
        (w, self.forced.map_or_else(|| self.inks[i].now(t), |f| f.text))
    }

    // ---------- drawing ----------
    /// True: a colour is still on its way.
    pub fn paint(&self, c: &mut Canvas, t: f64) -> bool {
        c.save();
        c.crisp(true);
        c.save();
        c.of_screen(self.look.bar_color.is_some()); // the colour of the window below was read from the screen
        c.fill(R::new(0., 0., self.whole as f32, BAR), 0., self.bg.now(t));
        c.restore();
        for (p, r) in &self.plan.parts {
            if !c.sees(R { x: r.x - SHADE, w: r.w + 2. * SHADE, ..*r }) { continue; }
            // So much that the mouse finds it, and not so much that anybody sees it. The whole height, up to the edge of the screen.
            let (x, right) = (r.x.floor(), r.right().ceil());
            c.fill(R::new(x, 0., right - x, BAR), 0., Colour::BLACK.a(0.004));
            self.item(c, *p, *r, t);
        }
        c.restore();
        self.bg.k.runs(t) || self.inks.iter().any(|i| i.k.runs(t))
    }
    fn item(&self, c: &mut Canvas, p: Part, r: R, t: f64) {
        let mark = if matches!(p, Part::Tray(_)) { Mark::Tray } else { Mark::Part(p) };
        let (w, ink) = self.wear(mark, p.left(), t);
        if p != Part::Note && (self.open == Some(p) || self.pressed == Some(p) || (p == Part::Search && self.search)) { c.fill(R::new(r.x - 3., 5., r.w + 6., 24.), 12., self.forced.map_or(w.open, |f| f.text.a(0.22))); }
        let (cx, cy) = r.mid();
        let inner = |pad: f32| R::new(r.x + pad, r.y, r.w - 2. * pad, r.h);
        let sign = |c: &mut Canvas, name: &str, size: f32| self.sign(c, &w, name, size, cx, cy, ink);
        match p {
            Part::Logo => {
                let at = R::new(cx - 9., cy - 9., 18., 18.);
                match &self.logo { Some(Logo::Picture(i)) => c.image(i, within(i, at), 1.), Some(Logo::Shape(i)) => c.image_mask(i, within(i, at), ink), None => {} }
            }
            // Its box cuts off what is too long, and with it the shadow.
            Part::App => { let at = inner(10.); c.save(); c.clip(R { y: 9., h: 16., ..at }, 0.); self.words(c, &w, &lists::name_of(self.front.as_ref()), &NAME, at, ink); c.restore(); }
            Part::Menu(v) => { self.words(c, &w, v.title(), &WORDS, inner(10.), ink); }
            Part::Clock => {
                let at = inner(10.);
                let Some((i, (x, wide))) = self.seconds().zip(self.ticks).filter(|(i, _)| self.clock.is_char_boundary(i + 2)) else { return self.words(c, &w, &self.clock, &CLOCK, at, ink) };
                // The seconds by themselves: softening the shadow of the whole clock every second would cost ten times as much. First all shadows, then the words.
                let parts = [(&self.clock[..i], 0.), (&self.clock[i..i + 2], x), (&self.clock[i + 2..], x + wide)].map(|(s, x)| (s, R { x: at.x + x, w: at.w + 1., y: at.y + (at.h - 16.) / 2., h: 16. }));
                for (blur, dy, col) in self.shades(&w) { for (s, r) in parts { c.text_shadow(s, &CLOCK, r, blur, dy, col, Align::Left); } }
                for (s, r) in parts { c.text(s, &CLOCK, r, ink, Align::Left); }
            }
            Part::Note => {
                let (text, wide) = (self.note.as_deref().unwrap_or(""), inner(10.));
                let n = c.broken(text, &NOTE, wide.w, 2).len() as f32;
                let at = R { y: r.y + (r.h - 15. * n) / 2., h: 15. * n, ..wide };
                c.save();
                c.clip(R { x: r.x, w: r.w, ..at }, 0.);
                for (blur, dy, col) in self.shades(&w) { c.lines_shadow(text, &NOTE, at, blur, dy, col, Align::Left, 2); }
                c.lines(text, &NOTE, at, ink, Align::Left, 2);
                c.restore();
            }
            Part::Media => sign(c, "music", 16.),
            Part::Search => sign(c, "search", 16.),
            Part::Moon => sign(c, "moon", 16.),
            Part::More => sign(c, "chevron", 10.),
            Part::Wifi => if let Some(s) = &self.status {
                let (name, faint) = words::link(&s.wifi, s.ethernet);
                self.sign(c, &w, name, 20., cx, cy, if faint { ink.a(0.4) } else { ink });
            },
            Part::Control => {
                if self.status.as_ref().is_some_and(|s| s.awake) {
                    let dark = self.sides.is_none_or(|s| s[1].bright);
                    c.fill(R::new(r.right() - 12., 8., 5., 5.), 2.5, Colour::hex(if dark { 0x30d158 } else { 0x34c759 }));
                }
                sign(c, "toggles", 15.);
            }
            Part::Numbers => if let Some(h) = self.numbers() {
                let mut x = r.x + 9.;
                for (name, v) in [("CPU ", h.cpu), ("RAM ", h.mem_percent)] {
                    let (v, a) = (format!("{v}%"), c.measure(name, &FIGURES));
                    let b = c.measure(&v, &BOLD);
                    self.words(c, &w, name, &FIGURES, R { x, w: a + 1., ..r }, ink);
                    self.words(c, &w, &v, &BOLD, R { x: x + a, w: b + 1., ..r }, ink);
                    x += up(a + b, self.scale) as f32 + 9.;
                }
            },
            Part::Weather => if let Some(s) = self.weather() {
                let at = R::new(r.x + 8., cy - 8.5, 17., 17.);
                c.svg_line(words::sky(s.code, s.day), 24., 24., at, 1.5, ink);
                self.words(c, &w, &s.degrees(self.set.fahrenheit), &CLOCK, R { x: r.x + 30., w: r.w - 38., ..r }, ink);
            },
            Part::Tray(i) => {
                let Some(icon) = self.icons().get(i) else { return };
                match self.pictures.iter().find(|p| p.0 == icon.id && p.1 == icon.v) {
                    Some((.., Some(both))) => { let i = &both[usize::from(!w.bright)]; c.image(i, within(i, R::new(cx - 8., cy - 8., 16., 16.)), 1.); }
                    Some((.., None)) => sign(c, "apps", 16.),
                    None => {}
                }
            }
            Part::Battery => if let Some(b) = self.battery() {
                let (words, charge) = self.halves(r);
                if self.plan.percent { let (w, ink) = self.wear(Mark::Percent, false, t); self.words(c, &w, &format!("{}%", b.percent), &FIGURES, R { w: words.w + 1., ..words }, ink); }
                let (w, ink) = self.wear(Mark::Charge, false, t);
                self.charge(c, &w, charge, ink);
            },
        }
    }
    /// text-shadow, the last one first: how soft, how far down, and the colour.
    fn shades(&self, w: &Wear) -> Vec<(f32, f32, Colour)> {
        let (k, l) = (|a| Colour::BLACK.a(a), |a| Colour::WHITE.a(a));
        if self.forced.is_some() { return vec![]; }
        match w.shade {
            Shade::None => vec![],
            Shade::Soft => vec![(4., 1., k(0.3)), (2., 0., k(0.22))],
            Shade::Strong => vec![(12., 0., k(0.35)), (5., 1., k(0.55)), (2., 0., k(0.5))],
            Shade::Light => vec![(12., 0., l(0.5)), (5., 0., l(0.6)), (2., 0., l(0.75))],
            Shade::Glow => { let g = if w.bright { k(0.8) } else { l(0.9) }; [8., 5., 4., 3., 2.].map(|b| (b, 0., g)).to_vec() }
        }
    }
    fn words(&self, c: &mut Canvas, w: &Wear, s: &str, f: &Font, r: R, ink: Colour) {
        // A line of 16 in the middle of the bar.
        let r = R { y: r.y + (r.h - 16.) / 2., h: 16., ..r };
        for (blur, dy, col) in self.shades(w) { c.text_shadow(s, f, r, blur, dy, col, Align::Left); }
        c.text(s, f, r, ink, Align::Left);
    }
    #[allow(clippy::too_many_arguments)]
    fn sign(&self, c: &mut Canvas, w: &Wear, name: &str, size: f32, cx: f32, cy: f32, ink: Colour) {
        for (blur, dy, col) in self.shades(w) { c.sign_shadow(vt_draw::glyph(name), size, cx, cy, blur, dy, col); }
        c.symbol(name, size, cx, cy, ink);
    }
    /// A full shape, bright as far as it is charged, with a bolt cut into it on the mains.
    fn charge(&self, c: &mut Canvas, w: &Wear, r: R, ink: Colour) {
        // It begins on a whole pixel and keeps its size.
        let (r, k, Some((i, lit))) = (c.snap(r), c.scale(), &self.cell) else { return };
        let r = R::new(r.x, r.y, i.w() as f32 / k, i.h() as f32 / k);
        let halo = match w.shade { _ if self.forced.is_some() => None, Shade::None => None, Shade::Soft | Shade::Strong => Some(Colour::BLACK.a(0.4)), Shade::Light => Some(Colour::WHITE.a(0.7)), Shade::Glow => Some(if w.bright { Colour::BLACK.a(0.8) } else { Colour::WHITE.a(0.9) }) };
        if let Some(h) = halo {
            // drop-shadow after drop-shadow: the second one also has the first one to throw it.
            if let Some(l) = lit { c.image_shadow(l, r.inset(-ROOM), 6., 0., h); }
            c.image_shadow(i, r, 3., 0., h);
        }
        c.image_mask(i, r, ink);
    }
    fn make_cell(&mut self) {
        self.cell = self.plan.of(Part::Battery).and(self.battery()).map(|b| {
            let i = cell(b.percent, b.charging, self.scale);
            let w = self.wears.iter().find(|w| w.0 == Mark::Charge).map(|w| w.1).filter(|w| w.shade == Shade::Glow);
            let lit = w.map(|w| {
                let (k, at) = (self.scale, R::new(ROOM, ROOM, i.w() as f32 / self.scale, i.h() as f32 / self.scale));
                render(at.w + 2. * ROOM, at.h + 2. * ROOM, k, |c| { c.image_shadow(&i, at, 3., 0., if w.bright { Colour::BLACK.a(0.8) } else { Colour::WHITE.a(0.9) }); c.image(&i, at, 1.); })
            });
            (i, lit)
        });
    }
}

/// `object-fit: contain`
fn within(i: &Image, r: R) -> R {
    let (w, h) = (i.w().max(1) as f32, i.h().max(1) as f32);
    let k = (r.w / w).min(r.h / h);
    R::new(r.x + (r.w - w * k) / 2., r.y + (r.h - h * k) / 2., w * k, h * k)
}

/// The battery as a shape, 26 x 13 css px at the scale `k`: its alpha counts.
fn cell(percent: u8, charging: bool, k: f32) -> Image {
    const BODY: &str = "M3.9 .5H19.1A3.9 3.9 0 0 1 23 4.4V8.6A3.9 3.9 0 0 1 19.1 12.5H3.9A3.9 3.9 0 0 1 0 8.6V4.4A3.9 3.9 0 0 1 3.9 .5Z";
    const END: &str = "M24.2 4.5c1 .3 1.5 1 1.5 2s-.5 1.7-1.5 2Z";
    const BOLT: &str = "M12.9 .6 7.6 7.2h3.3l-.9 5.2 5.4-6.7h-3.4Z";
    let (all, w, h) = (R::new(0., 0., 26. * k, 13. * k), (26. * k).ceil(), (13. * k).ceil());
    let ink = Colour::WHITE;
    let mut i = render(w, h, 1., |c| {
        c.svg(BODY, 26., 13., all, ink.a(0.42));
        c.svg(END, 26., 13., all, ink.a(0.5));
        c.save();
        c.clip(R { w: k * (23. * percent.min(100) as f32 / 100.).max(2.5), ..all }, 0.);
        c.svg(BODY, 26., 13., all, ink);
        c.restore();
    });
    if charging {
        let hole = render(w, h, 1., |c| { c.svg(BOLT, 26., 13., all, Colour::WHITE); c.svg_line(BOLT, 26., 13., all, 2.2, Colour::WHITE); });
        let bits = i.bits().iter().zip(hole.bits().as_chunks::<4>().0.iter().flat_map(|p| [p[3]; 4])).map(|(v, a)| (*v as u32 * (255 - a as u32) / 255) as u8).collect();
        i = Image::from_bgra(i.w(), i.h(), bits);
        i = render(w, h, 1., |c| { c.image(&i, R::new(0., 0., w, h), 1.); c.svg(BOLT, 26., 13., all, ink); });
    }
    i
}

/// Tray icons come in all colours; here they are signs like the others: grey, light on dark ground and dark on light. `filter` in menubar.css.
pub fn dyed(i: Image) -> [Image; 3] {
    let [dark, light] = [(1.7, 0.75), (0.55, 1.1)].map(|(bright, contrast)| {
        let mut bits = i.bits().to_vec();
        for p in bits.as_chunks_mut::<4>().0 {
            if p[3] == 0 { continue; }
            let a = p[3] as f32;
            let grey = (0.0722 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.2126 * p[2] as f32) / a;
            let v = (((grey * bright).min(1.) - 0.5) * contrast + 0.5).clamp(0., 1.);
            for c in &mut p[..3] { *c = (v * a + 0.5) as u8; }
        }
        Image::from_bgra(i.w(), i.h(), bits)
    });
    [dark, light, i]
}

/// The logo of an icon pack takes the ink of the bar when it is a plain shape; a picture with colours stays as it is.
pub fn logo(i: Image) -> Logo {
    let small = i.scaled(32, 32);
    let seen: Vec<[u8; 4]> = (0..32 * 32).map(|n| small.pixel(n % 32, n / 32)).filter(|p| p[3] > 200).collect();
    let near = |p: &[u8; 4]| { let c = &p[..3]; let (most, least) = (c.iter().max().unwrap_or(&0), c.iter().min().unwrap_or(&0)); most - least < 24 && p[0].abs_diff(seen[0][0]) < 60 };
    if !seen.is_empty() && seen.len() < 900 && seen.iter().all(near) { Logo::Shape(i) } else { Logo::Picture(i) }
}

#[cfg(test)]
#[path = "drawn_tests.rs"]
mod tests;
