//! What all cards share, after ui/widgets/kit.js and kit.css: what they know, how the glass looks, and what a face has to be able to do.
use super::when::Now;
use crate::{native::desk::Why, settings::Settings, widgets::{Device, Disk, Item, Reminder}, widgets_more::Money};
use std::{cell::OnceCell, collections::HashMap, hash::{DefaultHasher, Hash, Hasher}};
use vt_draw::{Align, Canvas, Colour, Font, Image, Name, Role, R};
use vt_search::weather::Weather;
use vt_system::usage::ScreenTime;

pub const WHITE: Colour = Colour::WHITE;
pub const BLACK: Colour = Colour::BLACK;
/// The round corner of a card.
pub const ROUND: f32 = 24.;

// ---------- what is known ----------
/// What the cards need of `vt_system::Status`. The cover of a song is a megabyte of letters there; here is only which one it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status { pub battery: Option<(u8, bool)>, pub muted: Option<bool>, pub dark: bool, pub awake: bool, pub cpu: u8, pub mem: u8, pub used_gb: f32, pub whole_gb: f32, pub media: Option<Media> }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Media { pub title: String, pub artist: String, pub app: String, pub playing: bool, pub at: u32, pub long: u32, pub art: Option<u64> }
impl Status {
    pub fn of(s: &vt_system::Status) -> Status {
        let media = s.media.as_ref().map(|m| Media { title: m.title.clone(), artist: m.artist.clone(), app: m.app.clone(), playing: m.playing, at: m.position_s, long: m.duration_s, art: m.art.as_deref().filter(|a| a.starts_with("data:image/")).map(super::run::number_of_art) });
        let h = &s.hardware;
        Status { battery: s.battery.as_ref().map(|b| (b.percent, b.charging)), muted: s.volume.as_ref().map(|v| v.muted), dark: s.dark_mode, awake: s.keep_awake, cpu: h.cpu, mem: h.mem_percent, used_gb: h.mem_used_gb, whole_gb: h.mem_total_gb, media }
    }
}
/// A file for the card Files.
#[derive(Clone, Debug, Default, PartialEq, Hash)]
pub struct File { pub path: String, pub name: String, pub kind: String, /** "PDF File", for a screen reader */ pub what: String, pub is_dir: bool, pub modified: u64, pub created: u64, pub online: bool }

/// Everything the cards were told. One for all of them, so ten cards ask once.
#[derive(Default)]
pub struct Data {
    pub settings: Settings,
    /// None: no place chosen, or no answer.
    pub weather: Option<Weather>,
    pub status: Option<Status>,
    pub reminders: Vec<Reminder>,
    pub devices: Vec<Device>,
    pub disks: Vec<Disk>,
    /// None: no answer yet.
    pub screen: Option<ScreenTime>,
    pub rates: Option<Money>,
    /// The processor in the last two minutes: when (ms) and percent.
    pub past: Vec<(i64, u8)>,
    /// By folder, "" for the usual one: what is in it (its name, the files), or why not.
    pub files: HashMap<String, Result<(String, Vec<File>), String>>,
    /// By folder: the paths of its pictures. None: it cannot be read.
    pub photos: HashMap<String, Option<Vec<String>>>,
    pub calendars: HashMap<String, super::events::Calendar>,
    pub pics: HashMap<Want, Option<Pic>>,
    /// Windows is asked for less motion: no second hand.
    pub calm: bool,
    /// "en-US"
    pub language: String,
    /// First day of the week, and which days are its end.
    pub week: (usize, [bool; 7]),
}
/// A picture, and the same without colours for clear glass.
pub struct Pic { own: Image, grey: OnceCell<Image>, pub tone: OnceCell<(f32, f32)> }
impl Pic {
    pub fn new(own: Image) -> Pic { Pic { own, grey: OnceCell::new(), tone: OnceCell::new() } }
    pub fn own(&self) -> &Image { &self.own }
}
/// A picture that a face needs. `Icon`: of an app or a file, so many pixels wide; `dir` as in native/pics.rs. `Thumb`: what a file shows itself.
/// `Photo`: the same, no larger than a card of w x h pixels needs it. `Cover`, `Back`: of the song with this number, and the same softened for behind it. `Glow`: the shadow under the words of a card.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Want { Icon { target: String, px: u32, dir: Option<String> }, Thumb { path: String, px: u32, of: u64 }, Photo { path: String, px: u32, w: u32, h: u32 }, Cover(u64), Back(u64), Glow(String) }
impl Data {
    pub fn pic(&self, w: &Want, l: &Look) -> Option<&Image> {
        let p = self.pics.get(w)?.as_ref()?;
        Some(if l.mono { p.grey.get_or_init(|| without_colour(&p.own)) } else { &p.own })
    }
}
fn without_colour(i: &Image) -> Image {
    let bits = i.bits().as_chunks::<4>().0.iter().flat_map(|p| { let v = (0.0722 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.2126 * p[2] as f32).round() as u8; [v, v, v, p[3]] }).collect();
    Image::from_bgra(i.w(), i.h(), bits)
}
pub fn hash(v: &impl Hash) -> u64 { let mut h = DefaultHasher::new(); v.hash(&mut h); h.finish() }

/// What a face sees when it is asked for something.
pub struct Ctx<'a> {
    pub item: &'a Item, pub d: &'a Data, pub now: Now,
    /// The mouse, css px in the card, and where a button went down that is still held.
    pub mouse: Option<(f32, f32)>, pub press: Option<(f32, f32)>,
    pub scale: f32,
}
impl Ctx<'_> {
    pub fn size(&self) -> &str { &self.item.size }
    pub fn hot(&self, r: R) -> bool { self.mouse.is_some_and(|(x, y)| r.has(x, y)) && self.press.is_none_or(|(x, y)| r.has(x, y)) }
    pub fn down(&self, r: R) -> bool { self.press.is_some_and(|(x, y)| r.has(x, y)) && self.mouse.is_some_and(|(x, y)| r.has(x, y)) }
    pub fn opt(&self, key: &str) -> &serde_json::Value { &self.item.opt[key] }
    pub fn word(&self, key: &str) -> &str { self.item.opt[key].as_str().unwrap_or_default() }
}

// ---------- what a click does ----------
/// The sentence is shown when it fails.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// A panel under the right end of the menu bar.
    Panel(&'static str, &'static str),
    /// The old page of the desktop, for whatever needs typing or a choice.
    Edit(Why),
    Media(&'static str),
    /// Other months of the large calendar; 0: this one.
    Month(i32),
    Tick(String),
    Look(String, String),
    Launch(String, String),
    Do(&'static str, &'static str),
    Switch(&'static str, bool, &'static str),
    /// The Task Manager of Windows.
    Tasks,
    /// Asks for a folder and keeps it as `folder`.
    Folder,
    /// These values become options of the card. It is kept, and all cards hear it.
    Keep(serde_json::Value),
    /// Nothing.
    Hint,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Spot { pub r: R, pub act: Act }

/// One kind of card. `x.item` is always of this kind.
pub trait Card {
    /// The colours of its own, over those of the glass.
    fn dress(&self, _x: &Ctx, _l: &mut Look) {}
    fn ground(&self, _x: &Ctx, l: &Look) -> Ground { Ground::Plate(l.plate) }
    /// Everything on the plate, css px from the corner of the card.
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look);
    /// A number for all that is shown: another one, and the card is drawn again.
    fn key(&self, x: &Ctx) -> u64;
    /// When something else will show although nobody says anything, unix ms. None: never.
    fn next(&self, _x: &Ctx) -> Option<i64> { None }
    /// The part that moves all the time. It is drawn 20 times a second without `hear` and `key`, and no other card is looked at for it.
    fn moves(&self, _x: &Ctx) -> Option<R> { None }
    fn wants(&self, _x: &Ctx) -> Vec<Want> { vec![] }
    /// Where a click does something; the last one that is hit counts.
    fn spots(&self, _x: &Ctx) -> Vec<Spot> { vec![] }
    /// There is news: what the face keeps for itself follows it.
    fn hear(&mut self, _x: &Ctx) {}
    /// A click was taken: what shows at once. The answer comes with `done`.
    fn took(&mut self, _a: &Act, _x: &Ctx) {}
    fn done(&mut self, _a: &Act, _ok: bool, _x: &Ctx) {}
    fn wheel(&mut self, _by: f32, _x: &Ctx) -> bool { false }
    /// What a screen reader reads: the words of the page, in its order. Asked only when a reader asks. What can be pressed lies where a click on its middle does it.
    fn names(&self, x: &Ctx) -> Vec<Name>;
    /// What a press on the element with this number does, when a click on its place would not do it.
    fn press(&self, _number: u64, _x: &Ctx) -> Option<Act> { None }
}
/// A thing for a screen reader. `key`: what makes it itself, so that its number stays the same while its words change.
pub fn say(key: impl Hash, role: Role, r: R, text: impl Into<String>) -> Name { Name::new(vt_draw::number_of(key), role, r, text) }
/// Words on a line of the card.
pub fn words(r: R, text: impl Into<String>) -> Name { let text = text.into(); Name::new(vt_draw::number_of(("words", &text)), Role::Text, r, text) }
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ground { Plate(Colour), Down(Colour, Colour) }

// ---------- the look ----------
/// The colours of a contrast theme of Windows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sys { pub canvas: Colour, pub text: Colour, pub light: Colour, pub on_light: Colour, pub grey: Colour, pub button: Colour, pub on_button: Colour }
/// The whole softened wallpaper, and where it lies counted from the corner of the card.
#[derive(Clone)]
pub struct Paper { pub image: Image, pub whole: R }
/// How the PC wants it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wish { pub dark: bool, pub mono: bool, pub solid: bool, pub more: bool, pub calm: bool, pub forced: Option<Sys> }
impl Wish {
    /// Whether a card at rest throws a shadow.
    pub fn shaded(&self) -> bool { !self.mono && self.forced.is_none() }
}
#[derive(Clone)]
pub struct Look {
    pub dark: bool, pub mono: bool, pub solid: bool, pub more: bool, pub calm: bool, pub forced: Option<Sys>, pub paper: Option<Paper>,
    pub plate: Colour, pub ink: Colour, pub ink2: Colour, pub line: Colour, pub fill: Colour, pub red: Colour, pub red_fill: Colour,
}
impl Look {
    /// `veil`: how much shade the wallpaper under the card needs.
    pub fn new(w: Wish, veil: f32, paper: Option<Paper>) -> Look {
        let dark = Look {
            dark: w.dark, mono: w.mono, solid: w.solid, more: w.more, calm: w.calm, forced: w.forced, paper,
            plate: Colour::hex(0x1c1c1e), ink: WHITE, ink2: WHITE.a(0.72), line: WHITE.a(0.14), fill: WHITE.a(0.1), red: Colour::hex(0xff6961), red_fill: Colour::hex(0xe0302a),
        };
        if w.mono { return Look { plate: Colour::hex(0x1c1c1e).a(veil.max(if w.dark { 0.5 } else { 0.14 }).min(1.)), ink2: WHITE.a(0.86), line: WHITE.a(0.22), fill: WHITE.a(0.16), red: WHITE, red_fill: WHITE.a(0.3), ..dark }; }
        if w.dark { return dark; }
        let ink = Colour::hex(0x1d1d1f);
        Look { plate: WHITE, ink, ink2: ink.a(0.74), line: BLACK.a(0.1), fill: BLACK.a(0.06), red: Colour::hex(0xd8302a), ..dark }
    }
    /// The last word, after the colours of the kind.
    pub fn end(&mut self) {
        if self.more { self.ink2 = self.ink; self.line = self.ink.a(0.6); }
        if let Some(s) = self.forced { (self.plate, self.ink, self.ink2, self.red) = (s.canvas, s.text, s.text, s.text); }
    }
    /// Whether a card at rest throws a shadow.
    pub fn shaded(&self) -> bool { !self.mono && self.forced.is_none() }
    /// The colour as it shows: on clear glass nothing keeps its own.
    pub fn g(&self, c: Colour) -> Colour { if self.mono { let v = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b; Colour { r: v, g: v, b: v, a: c.a } } else { c } }
    /// The dark or the light one.
    pub fn of(&self, dark: Colour, light: Colour) -> Colour { if self.dark { dark } else { light } }

    /// A piece of the plate, as it lies under everything.
    pub fn ground(&self, c: &mut Canvas, g: Ground, card: R, r: R, radius: f32) {
        if self.mono && self.forced.is_none() {
            if self.solid { return c.fill(r, radius, Colour::hex(0x2c2c2e)); }
            // Three on top of each other would show at the round edge: so the two under the wallpaper only where there is none.
            match &self.paper { Some(p) => c.image_window(&p.image, p.whole, r, radius, 1.), None => c.fill(r, radius, Colour::hex(0x3a3a3c)) }
            return c.fill(r, radius, self.plate);
        }
        match g {
            Ground::Plate(k) => c.fill(r, radius, k),
            Ground::Down(a, z) if r == card => c.gradient(r, radius, 180., &[(0., a), (1., z)]),
            Ground::Down(a, z) => { let at = |y: f32| a.mix(z, ((y - card.y) / card.h).clamp(0., 1.)); c.gradient(r, radius, 180., &[(0., at(r.y)), (1., at(r.bottom()))]) }
        }
    }
}

/// How far a window reaches over the edge of its card. A card has a sheet that is exactly as large as it is, so that every click beside it is one on the
/// desktop; its shadow has one of its own, through which the mouse goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rim { pub l: f32, pub t: f32, pub r: f32, pub b: f32 }
pub const BARE: Rim = Rim { l: 0., t: 0., r: 0., b: 0. };
pub const SHADE: Rim = Rim { l: 14., t: 10., r: 14., b: 16. };
/// While it is held by the mouse it is a little larger.
pub const HELD: Rim = Rim { l: 8., t: 8., r: 8., b: 8. };
pub const HELD_SHADE: Rim = Rim { l: 40., t: 24., r: 40., b: 56. };

/// The shadow of a card whose corner lies at 0, 0. False: on this ground it has none.
pub fn shadow(c: &mut Canvas, size: &str, l: &Look, lifted: bool) -> bool {
    let (w, h) = super::board::css(size);
    let r = R::new(0., 0., w, h);
    if lifted { c.shadow_spread(r, ROUND, 40., 18., -6., BLACK.a(0.5)); c.shadow(r, ROUND, 10., 2., BLACK.a(0.26)); }
    else if l.shaded() { c.shadow_spread(r, ROUND, 14., 4., -2., BLACK.a(if l.dark { 0.26 } else { 0.16 })); }
    lifted || l.shaded()
}
/// A card without its shadow; its corner lies at 0, 0.
pub fn draw(card: &dyn Card, c: &mut Canvas, x: &Ctx, l: &Look) {
    let (w, h) = super::board::css(x.size());
    let r = R::new(0., 0., w, h);
    let mut l = l.clone();
    card.dress(x, &mut l);
    l.end();
    c.save();
    c.crisp(true);
    if l.forced.is_some() { c.fill(r, ROUND, l.plate); c.stroke(r, ROUND, 1., l.ink); }
    else {
        l.ground(c, card.ground(x, &l), r, r, ROUND);
        if l.mono { c.stroke(r, ROUND, 0.5, WHITE.a(0.16)); rims(c, r, WHITE.a(0.27), WHITE.a(0.145)); } else { c.stroke(r, ROUND, 0.5, l.line); rims(c, r, WHITE.a(0.2), WHITE.a(0.2)); }
    }
    card.paint(c, x, &l);
    c.restore();
}
/// Only what stands on the plate: whoever asks has the glass already.
pub fn bare(card: &dyn Card, c: &mut Canvas, x: &Ctx, l: &Look) {
    let mut l = l.clone();
    card.dress(x, &mut l);
    l.end();
    c.save();
    c.crisp(true);
    card.paint(c, x, &l);
    c.restore();
}
/// The light on the upper and the lower edge: `inset 0 .5px .5px` and `inset 0 -.5px .5px`.
fn rims(c: &mut Canvas, r: R, top: Colour, low: Colour) {
    let r = c.snap(r);
    let (w, h, b) = (r.w, r.h, ROUND);
    let up = format!("M0 {b}A{b} {b} 0 0 1 {b} 0H{}A{b} {b} 0 0 1 {w} {b}A{b} {i} 0 0 0 {} .5H{b}A{b} {i} 0 0 0 0 {b}Z", w - b, w - b, i = b - 0.5);
    let down = format!("M0 {y}A{b} {b} 0 0 0 {b} {h}H{}A{b} {b} 0 0 0 {w} {y}A{b} {i} 0 0 1 {} {}H{b}A{b} {i} 0 0 1 0 {y}Z", w - b, w - b, h - 0.5, y = h - b, i = b - 0.5);
    c.svg(&up, w, h, r, top);
    c.svg(&down, w, h, r, low);
}

// ---------- small things ----------
pub const fn f(size: f32, weight: u16) -> Font { Font::new(size, weight) }
/// The words of a button: the browser takes away the narrow setting there.
pub const fn button(size: f32, weight: u16) -> Font { Font::new(size, weight).em(0.) }
/// The large thin figures, `--thin` in the pages.
pub fn thin(size: f32) -> Font { Font::new(size, 400).thin() }
/// A line of words whose line box is x, y, w, h.
#[allow(clippy::too_many_arguments)]
pub fn t(c: &mut Canvas, s: &str, font: Font, x: f32, y: f32, w: f32, h: f32, k: Colour) -> f32 { c.text(s, &font, R::new(x, y, w, h), k, Align::Left) }
#[allow(clippy::too_many_arguments)]
pub fn mid(c: &mut Canvas, s: &str, font: Font, x: f32, y: f32, w: f32, h: f32, k: Colour) -> f32 { c.text(s, &font, R::new(x, y, w, h), k, Align::Centre) }
#[allow(clippy::too_many_arguments)]
pub fn end(c: &mut Canvas, s: &str, font: Font, x: f32, y: f32, w: f32, h: f32, k: Colour) -> f32 { c.text(s, &font, R::new(x, y, w, h), k, Align::Right) }
/// A sentence in the middle whose lines are about equally long (`text-wrap: balance`). Says how many lines.
#[allow(clippy::too_many_arguments)]
pub fn even(c: &mut Canvas, s: &str, font: Font, x: f32, y: f32, w: f32, k: Colour, a: Align) -> usize {
    let n = c.broken(s, &font, w, 20).len();
    if n < 2 { return c.lines(s, &font, R::new(x, y, w, 100.), k, a, 20); }
    let (mut lo, mut hi) = (w / n as f32 / 2., w);
    while hi - lo > 0.5 { let m = (lo + hi) / 2.; if c.broken(s, &font, m, 20).len() <= n { hi = m; } else { lo = m; } }
    let left = match a { Align::Centre => (w - hi) / 2., Align::Right => w - hi, Align::Left => 0. };
    c.lines(s, &font, R::new(x + left, y, hi, 100.), k, a, 20)
}
/// A line that css draws as a border: whole pixels of the screen, rounded down, but at least one.
pub fn hair(c: &Canvas, css: f32) -> f32 { hair_at(c.scale(), css) }
pub fn hair_at(scale: f32, css: f32) -> f32 { (css * scale + 0.01).floor().max(1.) / scale }
/// A round box: its edges lie on whole pixels like those of every box.
pub fn disc(c: &mut Canvas, r: R, k: Colour) { let r = c.snap(r); let (x, y) = r.mid(); c.circle(x, y, r.w.min(r.h) / 2., k); }
/// The same with a border around it.
pub fn rimmed(c: &mut Canvas, r: R, border: f32, rim: Colour, k: Colour) { let r = c.snap(r); disc(c, r, rim); disc(c, r.inset(hair(c, border)), k); }
/// The picture of an app: a tile of 103 in a picture of 128. So wide is the picture when its tile is `tile` wide, in whole pixels of the screen,
/// and for so many pixels is asked.
pub fn tiled(tile: f32, scale: f32) -> (f32, u32) { let n = sharp(tile * 128. / 103., scale); (n as f32 / scale, n) }
pub fn sharp(css: f32, scale: f32) -> u32 { (css * scale).round().clamp(16., 1024.) as u32 }
/// `oklch(l c h)` in the numbers of the screen, 0 to 1.
pub fn oklch(l: f32, chroma: f32, h: f32) -> Colour { oklab(l, chroma * h.to_radians().cos(), chroma * h.to_radians().sin()) }
/// A gradient between two such colours: the browser mixes them in oklab, also where one of them is no colour of the screen.
pub fn oklch_stops(from: (f32, f32, f32), to: (f32, f32, f32)) -> Vec<(f32, Colour)> {
    let lab = |(l, c, h): (f32, f32, f32)| [l, c * h.to_radians().cos(), c * h.to_radians().sin()];
    let (a, z) = (lab(from), lab(to));
    (0..=16).map(|i| { let k = i as f32 / 16.; let m = |j: usize| a[j] + (z[j] - a[j]) * k; (k, oklab(m(0), m(1), m(2))) }).collect()
}
fn oklab(l: f32, a: f32, b: f32) -> Colour {
    let q = |x: f32, y: f32| (l + x * a + y * b).powi(3);
    let (l, m, s) = (q(0.396_337_78, 0.215_803_76), q(-0.105_561_346, -0.063_854_17), q(-0.089_484_18, -1.291_485_5));
    let out = |v: f32| (if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1. / 2.4) - 0.055 }).clamp(0., 1.);
    Colour { r: out(4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s), g: out(-1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s), b: out(-0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s), a: 1. }
}
/// Back: light, chroma, hue in degrees.
pub fn to_oklch(c: Colour) -> (f32, f32, f32) {
    let lin = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    let (r, g, b) = (lin(c.r), lin(c.g), lin(c.b));
    let (l, m, s) = ((0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt(), (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt(), (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt());
    let (a, b) = (1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s, 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s);
    (0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s, a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.))
}
/// `hsl(h s% l%)`, s and l from 0 to 1.
pub fn hsl(h: f32, s: f32, l: f32) -> Colour {
    let f = |n: f32| { let k = (n + h / 30.).rem_euclid(12.); l - s * l.min(1. - l) * (k - 3.).min(9. - k).clamp(-1., 1.) };
    Colour { r: f(0.), g: f(8.), b: f(4.), a: 1. }
}
/// `hash` of ui/widgets/faces/photos.js: a number for a word, the same one tomorrow and on the pages.
pub fn number_of(s: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for u in s.encode_utf16() { h = (h ^ u32::from(u)).wrapping_mul(0x0100_0193); }
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^ h >> 13
}

#[cfg(test)]
mod tests {
    use super::*;
    fn near(a: Colour, b: u32) -> bool { let b = Colour::hex(b); [(a.r, b.r), (a.g, b.g), (a.b, b.b)].iter().all(|(x, y)| (x - y).abs() < 0.006) }
    #[test]
    fn colours_as_css_has_them() {
        assert!(near(hsl(210., 0.48, 0.25), 0x21405e) && near(hsl(0., 1., 0.5), 0xff0000));
        assert!(near(oklch(0.627_96, 0.257_68, 29.234), 0xff0000) && near(oklch(1., 0., 0.), 0xffffff));
        for v in [0x0a7aff, 0xe0660a, 0x800080] { let (l, c, h) = to_oklch(Colour::hex(v)); assert!(near(oklch(l, c, h), v)); }
        assert_eq!(number_of("Night DriveThe Long Weekend") % 360, 156, "the page makes this hue of it");
    }
    #[test]
    fn clear_glass_is_as_clear_as_words_allow() {
        let l = |dark, veil| Look::new(Wish { dark, mono: true, ..Default::default() }, veil, None).plate.a;
        assert_eq!((l(true, 0.), l(false, 0.), l(true, 0.6), l(false, 0.3)), (0.5, 0.14, 0.6, 0.3));
        let c = Look::new(Wish { dark: false, mono: true, ..Default::default() }, 0., None);
        assert_eq!((c.ink, c.g(Colour::hex(0xff0000)).g), (WHITE, 0.2126), "white words and no colours, also with the light theme");
        let mut m = Look::new(Wish { dark: true, more: true, ..Default::default() }, 0., None);
        m.end();
        assert_eq!((m.ink2, m.line), (WHITE, WHITE.a(0.6)));
    }
}
