//! The sheet above the dock: a folder as a fan or as a grid, the windows of an app as pictures or as a list, and the one line after something was done.
//! "the sheet above", "window pictures", "a folder" of ui/dock.js. What is chosen on it goes back to the dock; its own window is there only while it shows.
use std::collections::HashMap;
use vt_draw::{number_of, render, Act, Align, Canvas, Colour, Face, Font, Image, Input, Look2, Name, Role, Sheet, R};
use vt_files::FileKind;
use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::{KillTimer, SetTimer, WM_TIMER}};

use super::{core::{Do, Dock, Pick, What, Win}, fan::{shorten, Around, Plan, GAP}, faces::MORE, geo::round, row::{at, inner, Names, NAME}, Msg};
use crate::{mouse::CssRect, native::hud::{glass::{self, Pane}, moves::{Move, EASE, EVEN, USUAL}}};

/// Around the sheet, inside of its window: room for the shadow.
const MARGIN: f64 = 44.;
const T: f64 = 140.;
const PLAIN: Font = Font::new(13., 400).line(16.);
/// The browser gives words inside of a button no letter-spacing.
const fn button(size: f32, weight: u16) -> Font { Font::new(size, weight).em(0.) }
const SMALL: Font = button(12., 500).line(15.);
const CAP: Font = button(11., 400);
const BUTTON: Font = button(13., 500);
const LINE: Font = button(13., 400);

#[derive(Clone)]
pub struct File { pub path: String, pub name: String, pub photo: bool, pub dir: bool, pub picture: Option<Image>, pub none: bool }
impl File {
    pub fn new(f: &vt_files::Item) -> File { File { path: f.path.clone(), name: f.name.clone(), photo: matches!(f.kind, FileKind::Image | FileKind::Video | FileKind::Pdf), dir: f.is_dir, picture: None, none: false } }
}
#[derive(Clone)]
pub struct Listed { pub hwnd: i64, pub text: String, pub front: bool, pub low: bool }
#[derive(Clone)]
pub enum Content {
    /// name, icon: of the app, for a window without a picture. more: how many windows have no room. high: of the pictures.
    Card { name: String, icon: Option<Image>, wins: Vec<Win>, more: usize, high: f64 },
    Windows { name: String, all: Vec<Listed> },
    /// high: of the pictures.
    Stack { files: Vec<File>, none: &'static str, high: f64 },
    Fan { plan: Plan, around: Around, files: Vec<File>, words: String },
    Note { text: String, undo: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Spot { Go(usize), Shut(usize), Look(usize), More, Whole, Undo }

/// What is on it, as the dock is now. icon: of the app whose windows are shown.
pub fn content(d: &Dock, icon: Option<Image>) -> Option<Content> {
    let p = d.pop.as_ref()?;
    let e = d.item(&p.id).map(|i| &i.e);
    let title = |w: &vt_win::WindowInfo, name: &str| if w.title.is_empty() { name.to_string() } else { w.title.clone() };
    Some(match p.what {
        What::Menu => return None,
        What::Card => { let e = e?; Content::Card { name: e.name.clone(), icon, wins: d.wins.clone(), more: e.windows.len().saturating_sub(d.wins.len()), high: d.level() } }
        What::Windows => { let e = e?; Content::Windows { name: e.name.clone(), all: e.windows.iter().map(|w| Listed { hwnd: w.hwnd, text: title(w, &e.name), front: w.focused, low: w.minimized }).collect() } }
        What::Note => Content::Note { text: d.note.clone(), undo: d.can_undo() },
        What::Stack => Content::Stack { files: d.files.iter().take(12).map(File::new).collect(), none: if d.files_ok { "This folder is empty." } else { "This folder can\u{2019}t be opened." }, high: grid_high(d) },
        What::Fan => { let plan = d.fan_plan()?; Content::Fan { around: plan.around(), files: d.files.iter().take(plan.shown).map(File::new).collect(), words: rest_words(d.files.len() - plan.shown, d.files.len() < super::ALL), plan } }
    })
}
/// Where it stands in the room of the dock: left, top, how wide and how high.
pub fn stand(d: &Dock, c: &Content) -> Option<(f64, f64, f64, f64)> {
    let (g, p) = (&d.g, d.pop.as_ref()?);
    let (w, h) = size(c, g.k);
    if let Content::Fan { around, .. } = c { return Some((round(p.x - around.x), g.h - p.low - h, w, h)); }
    let h = h.min(g.h - p.low - 8.);
    Some((round((p.x - w / 2.).clamp(8., (g.w - w - 8.).max(8.))), g.h - p.low - h, w, h))
}

/// How wide and how high it is, css px.
pub fn size(c: &Content, k: f64) -> (f64, f64) {
    match c {
        Content::Card { wins, more, high, .. } => { let n = wins.len() as f64; (14. + n * 212. + (n - 1.).max(0.) * 2. + if *more > 0 { 50. } else { 0. }, 14. + high + 33.) }
        Content::Windows { all, .. } => (360., 16. + 24. + all.len() as f64 * 28.),
        Content::Stack { files, high, .. } => (432., 18. + 34. + if files.is_empty() { 68. } else { files.len().div_ceil(4) as f64 * (high + 48.) }),
        Content::Fan { around, .. } => (around.w, around.h),
        Content::Note { text, undo } => {
            let mut wide = 0.; let mut undo_w = 0.; let mut lines = 1;
            render(1., 1., k as f32, |p| { wide = p.measure(text, &PLAIN); undo_w = p.measure("Undo", &BUTTON) + 28.; let most = 420. - 24. - if *undo { undo_w + 12. } else { 8. }; if wide > most { lines = p.broken(text, &PLAIN, most, 4).len(); wide = most; } });
            ((24. + wide + if *undo { undo_w + 12. } else { 8. }) as f64, (16. + lines as f64 * 16.).max(44.))
        }
    }
}
/// How high the pictures of the grid are: as tall as the room above the dock allows without scrolling. 48 px per row are padding and the two lines of a name.
pub fn grid_high(d: &Dock) -> f64 { (((d.g.h - d.g.near() - 8. - 52.) / (d.files.len().min(12).div_ceil(4).max(1)) as f64).floor() - 48.).clamp(36., 64.) }
/// The words of the last place of a fan.
pub fn rest_words(more: usize, whole: bool) -> String { if more == 0 { "Open in Finder".into() } else { format!("{}{} More in Finder", super::core::figures(more), if whole { "" } else { "+" }) } }
/// The names as they stand in the capsules of a fan, the last one too, and how wide each capsule is.
pub fn names(plan: &Plan, files: &[File], words: &str, k: f64) -> Vec<(String, f64)> {
    let mut out = vec![];
    render(1., 1., k as f32, |c| {
        let one = |s: String| { let w = (c.measure(&s, &BUTTON) as f64 + 24.).min(268.); (s, w) };
        out = files.iter().take(plan.shown).map(|f| one(shorten(&f.name, |s| c.measure(s, &NAME) as f64))).chain([one(words.into())]).collect();
    });
    out
}

/// Colours of a sheet by the tone of its glass: tokens.css. `well`: it is light over white, where white wells cannot be seen.
#[derive(Clone, Copy)]
struct Tones { ink: Colour, ink2: Colour, fill: Colour, hover: Colour, press: Colour, stroke: Colour, ground: Colour }
impl Tones {
    fn of(dark: bool, well: bool) -> Tones {
        let (w, b) = (Colour::WHITE, Colour::BLACK);
        if dark { return Tones { ink: w, ink2: w.a(0.82), fill: w.a(0.11), hover: w.a(0.18), press: w.a(0.27), stroke: w.a(0.14), ground: Colour::hex(0x1e1e1e) }; }
        let ink = Colour::hex(0x15141a);
        Tones { ink, ink2: ink.a(0.78), fill: if well { b.a(0.05) } else { w.a(0.4) }, hover: if well { b.a(0.09) } else { w.a(0.62) }, press: if well { b.a(0.15) } else { w.a(0.8) }, stroke: b.a(0.1), ground: w }
    }
}

pub struct Show {
    /// `name`: of the icon it belongs to, for a screen reader.
    pub turn: u64, pub id: String, pub name: String, pub content: Content, pub names: Vec<(String, f64)>,
    /// The sheet in its window, css px, and the glass under it; None: it needs none.
    pub at: R, pub k: f64, pub pane: Option<Pane>, pub tones: Names, pub dark: bool, pub still: bool,
}
pub enum Say { Show(Box<Show>), Picture(u64, usize, Option<Image>), Go }

/// A piece of a place of the fan, drawn and turned, and where the middle of the icon lies from its corner (css px).
struct Piece { image: Image, x: f64, y: f64 }
/// A place of the fan: its picture and its name. lit: the same under the pointer.
/// key: whether the pointer is on it (0, 1; 2: draw it anew), and whether it is pressed.
struct Leaf { plain: [Piece; 2], lit: Option<[Piece; 2]>, key: (u8, bool) }

pub struct Above {
    /// Its own window and that of the dock; None in tests.
    s: Option<(Sheet<Say>, Sheet<Msg>)>, show: Option<Show>, leaves: Vec<Leaf>, over: Option<Spot>, press: Option<Spot>, lights: HashMap<Spot, Move>, inside: bool,
    seen: Move, come: Move, since: f64, going: bool, scroll: f32, hint: Option<Sheet<()>>,
}

impl Above {
    pub fn new(s: Option<(Sheet<Say>, Sheet<Msg>)>) -> Above {
        Above { s, show: None, leaves: vec![], over: None, press: None, lights: HashMap::new(), inside: false, seen: Move::at(0.), come: Move::at(0.), since: 0., going: false, scroll: 0., hint: None }
    }
    pub fn say(&mut self, m: Say, now: f64) {
        match m {
            Say::Show(mut s) => {
                let fresh = self.show.as_ref().is_none_or(|w| w.turn != s.turn);
                // Filled anew: the pictures it has stay.
                if let (false, Some(Content::Stack { files: old, .. } | Content::Fan { files: old, .. }), Content::Stack { files, .. } | Content::Fan { files, .. }) = (fresh, self.show.as_ref().map(|w| &w.content), &mut s.content) {
                    for (f, o) in files.iter_mut().zip(old) { if f.picture.is_none() { (f.picture, f.none) = (o.picture.clone(), o.none); } }
                    self.leaves.clear();
                }
                let still = s.still;
                let ms = |v: f64| if still { 0. } else { v };
                self.going = false;
                if fresh { (self.over, self.press, self.scroll) = (None, None, 0.); self.lights.clear(); self.leaves.clear(); }
                self.show = Some(*s);
                let begun = std::time::Instant::now();
                self.leaves();
                // They come out of the icon when they are drawn, not while.
                let now = now + begun.elapsed().as_secs_f64() * 1000.;
                if fresh { self.since = if still { now - 1000. } else { now }; }
                self.seen.go(1., now, ms(110.), EVEN);
                self.come.go(1., now, ms(200.), EASE);
            }
            Say::Picture(turn, i, p) => {
                let Some(s) = self.show.as_mut().filter(|s| s.turn == turn) else { return };
                let files = match &mut s.content { Content::Stack { files, .. } | Content::Fan { files, .. } => files, _ => return };
                if let Some(f) = files.get_mut(i) { f.none = p.is_none(); f.picture = p; }
                if let Some(l) = self.leaves.get_mut(i) { l.key.0 = 2; self.leaf(i); }
            }
            Say::Go => {
                let still = self.show.as_ref().is_some_and(|s| s.still);
                self.going = true;
                self.seen.go(0., now, if still { 0. } else { 110. }, EVEN);
                self.come.go(0., now, if still { 0. } else { 200. }, EASE);
            }
        }
    }
    /// All of it is gone: the window is given back.
    fn gone(&self, now: f64) -> bool { self.going && !self.seen.runs(now) }

    // ---------- where things are ----------
    /// What lies under a point of the window.
    fn under(&self, x: f32, y: f32) -> Option<Spot> {
        let s = self.show.as_ref()?;
        let (x, y) = (x - s.at.x, y - s.at.y);
        let inside = x >= 0. && y >= 0. && x < s.at.w && y < s.at.h;
        match &s.content {
            Content::Card { wins, more, high, .. } => {
                if !inside { return None; }
                for i in 0..wins.len() {
                    let r = R::new(7. + i as f32 * 214., 7., 212., *high as f32 + 33.);
                    if R::new(r.x + 1., r.y + 1., 22., 22.).inset(-3.).has(x, y) { return Some(Spot::Shut(i)); }
                    if r.has(x, y) { return Some(Spot::Go(i)); }
                }
                (*more > 0 && more_at(wins.len(), *high).has(x, y)).then_some(Spot::More)
            }
            Content::Windows { all, .. } => {
                if !inside { return None; }
                let i = ((y - 32. + self.scroll) / 28.).floor();
                if y < 32. || i < 0. || i as usize >= all.len() { return None; }
                if (8. ..320.).contains(&x) { Some(Spot::Go(i as usize)) } else if (324. ..352.).contains(&x) { Some(Spot::Shut(i as usize)) } else { None }
            }
            Content::Stack { files, high, .. } => {
                if !inside { return None; }
                if whole_at(s.at).has(x, y) { return Some(Spot::Whole); }
                (0..files.len()).find_map(|i| {
                    let r = cell_at(i, *high);
                    if R::new(r.right() - 28., r.y + 4., 22., 22.).inset(-3.).has(x, y) { return Some(Spot::Look(i)); }
                    r.has(x, y).then_some(Spot::Go(i))
                })
            }
            Content::Fan { plan, around, .. } => {
                let wide: Vec<f64> = s.names.iter().map(|n| n.1).collect();
                let (i, px, py) = plan.under(around, &wide, x as f64, y as f64)?;
                let half = plan.size / 2.;
                Some(if i < plan.shown && (px + half - 7.).powi(2) + (py + half - 7.).powi(2) <= 14. * 14. { Spot::Look(i) } else { Spot::Go(i) })
            }
            Content::Note { undo, .. } => (*undo && inside && undo_at(s.at).has(x, y)).then_some(Spot::Undo),
        }
    }
    fn light(&self, s: Spot, now: f64) -> f32 { self.lights.get(&s).map_or(0., |m| m.now(now)) }

    // ---------- the mouse ----------
    fn aim(&mut self, to: Option<Spot>, now: f64) {
        if self.over == to { return; }
        let was = std::mem::replace(&mut self.over, to);
        let mut turn = |s: Spot, on: f32| self.lights.entry(s).or_insert(Move::at(1. - on)).go(on, now, if matches!(s, Spot::Shut(_) | Spot::Look(_)) { 110. } else { T }, USUAL);
        if let Some(w) = was { turn(w, 0.); }
        if let Some(t) = to { turn(t, 1.); }
        self.leaves();
    }
    pub fn feel(&mut self, i: Input, now: f64) -> Option<Pick> {
        if self.going { return None; }
        match i {
            Input::Move { x, y } => {
                let to = self.under(x, y);
                self.aim(to, now);
                None
            }
            Input::Leave => { self.aim(None, now); None }
            Input::Lost => { self.press = None; None }
            Input::Down { x, y, .. } => { self.press = self.under(x, y); let to = self.press; self.aim(to, now); self.leaves(); None }
            Input::Up { x, y, button } => {
                let was = self.press.take();
                self.leaves();
                let spot = was.filter(|p| self.under(x, y) == Some(*p))?;
                // The middle button closes the window of a picture.
                let spot = match (button, spot) { (0, s) => s, (1, Spot::Go(i)) if matches!(self.show.as_ref()?.content, Content::Card { .. }) => Spot::Shut(i), _ => return None };
                self.chosen(spot)
            }
            Input::Wheel { by, .. } => {
                let s = self.show.as_ref()?;
                if let Content::Windows { all, .. } = &s.content { self.scroll = (self.scroll + by * 100.).clamp(0., (40. + all.len() as f32 * 28. - s.at.h).max(0.)); }
                None
            }
            _ => None,
        }
    }
    fn chosen(&self, s: Spot) -> Option<Pick> {
        let focus = |hwnd| Pick::Do(Do::Window { hwnd, action: "focus" });
        Some(match (&self.show.as_ref()?.content, s) {
            (_, Spot::Undo) => Pick::Undo, (_, Spot::More) => Pick::List, (_, Spot::Whole) => Pick::Whole,
            (Content::Card { wins, .. }, Spot::Go(i)) => focus(wins.get(i)?.w.hwnd),
            (Content::Card { wins, .. }, Spot::Shut(i)) => Pick::Shut(wins.get(i)?.w.hwnd),
            (Content::Windows { all, .. }, Spot::Go(i)) => focus(all.get(i)?.hwnd),
            (Content::Windows { all, .. }, Spot::Shut(i)) => Pick::Shut(all.get(i)?.hwnd),
            (Content::Fan { plan, .. }, Spot::Go(i)) if i == plan.shown => Pick::Whole,
            (Content::Fan { files, .. } | Content::Stack { files, .. }, Spot::Go(i)) => Pick::Do(Do::OpenFile(files.get(i)?.path.clone())),
            (Content::Fan { files, .. } | Content::Stack { files, .. }, Spot::Look(i)) => Pick::Do(Do::Look(files.get(i)?.path.clone())),
            _ => return None,
        })
    }

    // ---------- the leaves of a fan ----------
    /// Those that look different now are drawn anew. Not inside of `paint`.
    fn leaves(&mut self) {
        let Some(Show { content: Content::Fan { plan, .. }, .. }) = &self.show else { return };
        for i in 0..plan.places.len() { self.leaf(i); }
    }
    fn leaf(&mut self, i: usize) {
        let (over, press) = (self.over, self.press);
        let Some(s) = &self.show else { return };
        let k = s.k;
        let Content::Fan { plan, around, files, .. } = &s.content else { return };
        let on = matches!(over, Some(Spot::Go(j) | Spot::Look(j)) if j == i);
        let key = (u8::from(on), press == Some(Spot::Go(i)));
        if self.leaves.get(i).is_some_and(|l| l.key == key) { return; }
        let place = plan.places[i];
        // Its middle in the window.
        let (mx, my) = (s.at.x as f64 + around.x + place.x, s.at.y as f64 + around.h + place.y);
        let make = |lit: bool, look: Option<bool>| {
            let (half, w) = (plan.size / 2., s.names[i].1);
            let (f, size) = (files.get(i).filter(|_| i < plan.shown), plan.size as f32);
            let side = if plan.turned { half + GAP - 7. } else { -half - GAP - w - 7. };
            [
                turned((-half - 18., -half - 18., plan.size + 36., plan.size + 42.), place.lean, (mx, my), k, &|c| leaf(c, size, f, &s.tones, s.dark, key.1, look)),
                turned((side, -19., w + 14., 39.), place.lean, (mx, my), k, &|c| tag(c, size, plan.turned, &s.names[i], &s.tones, lit)),
            ]
        };
        let plain = make(false, None);
        let lit = on.then(|| make(true, (i < plan.shown).then_some(over == Some(Spot::Look(i)))));
        // While the light goes out the lit one is still needed.
        let old = self.leaves.get_mut(i).and_then(|l| l.lit.take());
        let l = Leaf { plain, lit: lit.or(old), key };
        if i < self.leaves.len() { self.leaves[i] = l; } else { self.leaves.push(l); }
    }

    // ---------- drawing ----------
    pub fn draw(&mut self, c: &mut Canvas, now: f64) -> bool {
        let Some(s) = &self.show else { return false };
        let come = self.come.now(now);
        if let Some((w, _)) = &self.s { w.alpha(self.seen.now(now)); }
        let r = s.at;
        c.save();
        // From where it comes: `.sheet.away` and `#pop.stack.away` in the css.
        let (dy, small) = match s.content { Content::Card { .. } | Content::Stack { .. } => (10., 0.95), Content::Fan { .. } => (0., 1.), _ => (-4., 0.985) };
        if come < 1. { c.translate(0., dy * (1. - come)); c.zoom(small + (1. - small) * come, r.mid().0, r.bottom()); }
        let well = s.pane.as_ref().is_some_and(|p| p.tint.white || p.glass.is_none());
        let t = Tones::of(s.dark, well);
        if let Some(p) = &s.pane { glass::lay(c, r, 22., p); }
        if !matches!(s.content, Content::Fan { .. }) { c.crisp(come >= 1.); }
        let mut more = false;
        match &s.content {
            Content::Card { wins, more: rest, high, icon, name } => {
                for (i, w) in wins.iter().enumerate() { self.win(c, R::new(r.x + 7. + i as f32 * 214., r.y + 7., 212., *high as f32 + 33.), i, w, name, icon.as_ref(), &t, now); }
                if *rest > 0 {
                    let b = more_at(wins.len(), *high).moved(r.x, r.y);
                    c.fill(b, 18., t.hover.mix(t.press, self.light(Spot::More, now)));
                    c.text(&format!("+{rest}"), &button(13., 600), b, t.ink, Align::Centre);
                }
            }
            Content::Windows { name, all } => self.list(c, r, name, all, &t, now),
            Content::Stack { files, none, high } => {
                if files.is_empty() { c.text(none, &PLAIN, R::new(r.x + 20., r.y + 36., r.w - 40., 16.), t.ink2, Align::Centre); }
                for (i, f) in files.iter().enumerate() { self.cell(c, cell_at(i, *high).moved(r.x, r.y), i, f, *high as f32, &t, now); }
                let b = whole_at(r).moved(r.x, r.y);
                c.fill(b, 14., t.hover.mix(t.press, self.light(Spot::Whole, now)));
                c.text("Open in Finder", &BUTTON, b, t.ink, Align::Centre);
            }
            Content::Note { text, undo } => {
                let most = r.w - 24. - if *undo { undo_at(r).w + 12. } else { 8. };
                // On whole pixels it can be a trace narrower than its words.
                let most = most + 1.5;
                let n = c.broken(text, &PLAIN, most, 4).len().max(1) as f32;
                c.lines(text, &PLAIN, R::new(r.x + 16., r.y + (r.h - n * 16.) / 2., most, n * 16.), t.ink, Align::Left, 4);
                if *undo {
                    let b = undo_at(r).moved(r.x, r.y);
                    c.fill(b, 14., t.hover.mix(t.press, self.light(Spot::Undo, now)));
                    c.text("Undo", &BUTTON, b, t.ink, Align::Centre);
                }
            }
            Content::Fan { plan, around, .. } => {
                let ms = now - self.since;
                more = !plan.risen(ms);
                for (i, l) in self.leaves.iter().enumerate() {
                    let (away, k, seen) = if more { plan.rise(i, ms) } else { (0., 1., 1.) };
                    if seen <= 0. { continue; }
                    let p = plan.places[i];
                    let (mx, my) = (r.x as f64 + around.x + p.x * (1. - away), r.y as f64 + around.h + p.y * (1. - away));
                    let scale = c.scale() as f64;
                    let mut draw = |all: &[Piece; 2], opacity: f32| for q in all { c.image(&q.image, at(mx - q.x * k, my - q.y * k, q.image.w() as f64 / scale * k, q.image.h() as f64 / scale * k), opacity); };
                    let lit = self.light(Spot::Go(i), now).max(self.light(Spot::Look(i), now));
                    let over = l.lit.as_ref().filter(|_| lit > 0.);
                    if over.is_none() || lit < 1. { draw(&l.plain, seen as f32); }
                    if let Some(over) = over { draw(over, seen as f32 * lit); }
                }
            }
        }
        c.restore();
        more || self.seen.runs(now) || self.come.runs(now) || self.lights.values().any(|m| m.runs(now))
    }
    /// A window: its picture and its name.
    #[allow(clippy::too_many_arguments)]
    fn win(&self, c: &mut Canvas, r: R, i: usize, w: &Win, name: &str, icon: Option<&Image>, t: &Tones, now: f64) {
        let (over, shut) = (self.light(Spot::Go(i), now).max(self.light(Spot::Shut(i), now)), self.light(Spot::Shut(i), now));
        if over > 0. { c.fill(r, 15., t.hover.a(t.hover.a * over)); }
        let f = R::new(r.x + 6., r.y + 6., 200., r.h - 33.);
        match &w.picture {
            Some(p) if p.w() > 0 && p.h() > 0 => {
                let k = (f.w / p.w() as f32).min(f.h / p.h() as f32).min(1.);
                let (pw, ph) = (p.w() as f32 * k, p.h() as f32 * k);
                let to = c.snap(R::new(f.x + (f.w - pw) / 2., f.y + (f.h - ph) / 2., pw, ph));
                c.shadow(to, 9., 10., 3., Colour::BLACK.a(0.24));
                c.stroke_out(to, 9., 0.5, t.stroke);
                c.image_round(p, to, 9., 1.);
            }
            _ => {
                c.fill(f, 9., t.fill); c.stroke(f, 9., 0.5, t.stroke);
                let high = if w.why.is_empty() { 60. } else { 78. };
                let y = f.y + (f.h - high) / 2.;
                match icon { Some(p) => c.image(p, R::new(f.mid().0 - 30., y, 60., 60.), 1.), None => c.symbol("open", 16., f.mid().0, y + 30., t.ink) }
                c.text(w.why, &CAP, R::new(f.x, y + 64., f.w, 14.), t.ink2, Align::Centre);
            }
        }
        let text = if w.failed { "This window did not close." } else if w.w.title.is_empty() { name } else { &w.w.title };
        c.text(text, &SMALL, R::new(r.x + 10., r.bottom() - 22., 192., 16.), t.ink, Align::Centre);
        if over > 0. { round_button(c, R::new(r.x + 1., r.y + 1., 22., 22.), "close", 9., over, shut, t); }
    }
    #[allow(clippy::too_many_arguments)]
    fn cell(&self, c: &mut Canvas, r: R, i: usize, f: &File, high: f32, t: &Tones, now: f64) {
        let (over, look) = (self.light(Spot::Go(i), now).max(self.light(Spot::Look(i), now)), self.light(Spot::Look(i), now));
        if over > 0. { c.fill(r, 14., t.hover.a(t.hover.a * over)); }
        let b = R::new(r.x + 5., r.y + 8., r.w - 10., high);
        match &f.picture {
            Some(p) if p.w() > 0 && p.h() > 0 => {
                // The size that was asked for is the one it has in css px.
                let k = (b.w * if f.photo { 0.88 } else { 1. } / p.w() as f32).min(high / p.h() as f32).min(1.);
                let (w, h) = (p.w() as f32 * k, p.h() as f32 * k);
                let to = c.snap(R::new(b.mid().0 - w / 2., b.mid().1 - h / 2., w, h));
                if f.photo {
                    c.shadow(to, 4., 6., 2., Colour::BLACK.a(0.26));
                    c.stroke_out(to, 4., 0.5, Colour::BLACK.a(0.16));
                    c.image_round(p, to, 4., 1.);
                } else { c.image(p, to, 1.); }
                if self.press == Some(Spot::Go(i)) { c.image_mask(p, to, Colour::BLACK.a(0.4)); }
            }
            _ if f.none => c.symbol(if f.dir { "folder" } else { "file" }, 32., b.mid().0, b.mid().1, t.ink),
            _ => {}
        }
        c.lines(&broken_name(&f.name), &SMALL, R::new(r.x + 5., r.y + 8. + high + 5., r.w - 10., 30.), t.ink, Align::Centre, 2);
        if over > 0. { round_button(c, R::new(r.right() - 28., r.y + 4., 22., 22.), "eye", 12., over, look, t); }
    }
    fn list(&self, c: &mut Canvas, r: R, name: &str, all: &[Listed], t: &Tones, now: f64) {
        c.text(name, &Font::new(11., 600), R::new(r.x + 17., r.y + 12., r.w - 34., 14.), t.ink2, Align::Left);
        c.save();
        c.clip(R::new(r.x, r.y + 32., r.w, r.h - 40.), 0.);
        for (i, w) in all.iter().enumerate() {
            let b = R::new(r.x + 8., r.y + 32. + i as f32 * 28. - self.scroll, 312., 28.);
            if !c.sees(b) { continue; }
            if self.over == Some(Spot::Go(i)) { c.fill(b, 7., t.hover); }
            if w.front { c.symbol("check", 11., b.x + 14., b.mid().1, t.ink); } else if w.low { diamond(c, b.x + 14., b.mid().1, t.ink); }
            c.text(&w.text, &LINE, R::new(b.x + 24., b.y + 6., b.w - 33., 16.), t.ink, Align::Left);
            let x = R::new(b.right() + 4., b.y, 28., 28.);
            let over = self.light(Spot::Shut(i), now);
            if over > 0. { c.fill(x, 14., t.press.a(t.press.a * over)); }
            c.symbol("close", 13., x.mid().0, x.mid().1, t.ink);
        }
        c.restore();
    }
}
fn more_at(n: usize, high: f64) -> R { R::new(7. + n as f32 * 214. + 6., 7. + (high as f32 + 33. - 36.) / 2., 36., 36.) }
fn cell_at(i: usize, high: f64) -> R { let h = high as f32 + 48.; R::new(10. + (i % 4) as f32 * 103., 10. + (i / 4) as f32 * h, 103., h) }
/// "Open in Finder" at the lower edge of the grid, "Undo" at the right of the note.
fn whole_at(r: R) -> R { R::new((r.w - WHOLE) / 2., r.h - 36., WHOLE, 28.) }
fn undo_at(r: R) -> R { R::new(r.w - 8. - UNDO, (r.h - 28.) / 2., UNDO, 28.) }
/// Their words are always the same: so wide they are in the page.
const WHOLE: f32 = 118.95;
const UNDO: f32 = 61.33;

/// `.round.shut` and `.round.look`: small, seen only under the pointer.
fn round_button(c: &mut Canvas, r: R, sign: &str, size: f32, seen: f32, over: f32, t: &Tones) {
    c.save();
    c.opacity(seen);
    c.shadow(r, 11., 6., 2., Colour::BLACK.a(0.3));
    c.stroke_out(r, 11., 0.5, t.stroke);
    c.fill(r, 11., t.ground.mix(Colour::WHITE, over));
    c.symbol(sign, size, r.mid().0, r.mid().1, t.ink.mix(Colour::hex(0x1d1d1f), over));
    c.restore();
}
fn diamond(c: &mut Canvas, x: f32, y: f32, ink: Colour) {
    let (x, y) = c.snap(R::new(x - 3., y - 3., 6., 6.)).mid();
    c.svg("M4.95 .3Q5 .25 5.05 .3L9.7 4.95Q9.75 5 9.7 5.05L5.05 9.7Q5 9.75 4.95 9.7L.3 5.05Q.25 5 .3 4.95Z", 10., 10., R::new(x - 4.35, y - 4.35, 8.7, 8.7), ink);
}
/// A long last word breaks before its ending, not in the middle of it.
fn broken_name(name: &str) -> String {
    let last = name.rsplit(' ').next().unwrap_or(name);
    match name.rfind('.').filter(|i| last.chars().count() >= 14 && *i > name.len() - last.len() && name[i + 1..].chars().all(|c| c.is_alphanumeric() || c == '_') && *i + 1 < name.len()) {
        Some(i) => format!("{}\u{200b}{}", &name[..i], &name[i..]),
        None => name.into(),
    }
}

/// The picture of a place, not turned: 0, 0 is its middle. look: the button at its corner, and whether the pointer is on that.
fn leaf(c: &mut Canvas, size: f32, f: Option<&File>, t: &Names, dark: bool, pressed: bool, look: Option<bool>) {
    let half = size / 2.;
    let all = R::new(-half, -half, size, size);
    let black = |a| Colour::BLACK.a(a);
    match f {
        Some(f) => match &f.picture {
            Some(p) if p.w() > 0 && p.h() > 0 => {
                let k = size / p.w().max(p.h()) as f32;
                let (w, h) = (p.w() as f32 * k, p.h() as f32 * k);
                let r = R::new(-w / 2., -h / 2., w, h);
                if f.photo {
                    c.shadow(r, 5., 12., 6., black(0.3)); c.shadow(r, 5., 1., 0., black(0.4));
                    c.image_round(p, r, 5., 1.);
                    if pressed { c.fill(r, 5., black(0.4)); }
                } else { c.image_shadow(p, r, 7., 5., black(0.3)); c.image(p, r, 1.); if pressed { c.image_mask(p, r, black(0.4)); } }
            }
            _ if f.none => c.symbol(if f.dir { "folder" } else { "file" }, size * 0.7, 0., 0., t.ink),
            _ => {}
        },
        // The way to the rest: a disc with a bent arrow.
        None => {
            c.shadow(all, half, 8., 2., black(0.16));
            c.fill(all, half, t.ground);
            c.stroke(all, half, if t.forced { 1. } else { 0.67 }, if t.forced { t.rim } else { black(0.14) });
            c.svg(MORE, 100., 100., all.inset(size * 0.16), t.ink.a(0.8));
        }
    }
    if let Some(over) = look { round_button(c, R::new(-half - 4., -half - 4., 22., 22.), "eye", 12., 1., if over { 1. } else { 0. }, &Tones::of(dark, false)); }
}
/// Its name in a capsule beside it.
fn tag(c: &mut Canvas, size: f32, turned: bool, name: &(String, f64), t: &Names, lit: bool) {
    let (half, w) = (size / 2., name.1 as f32);
    let r = R::new(if turned { half + GAP as f32 } else { -half - GAP as f32 - w }, -12., w, 24.);
    if !t.forced { c.shadow(r, 12., 5., 1., Colour::BLACK.a(0.1)); }
    t.capsule(c, r, 12., if lit { t.lit } else { t.ground });
    c.text(&name.0, &BUTTON, R::new(r.x + 12., r.y, inner(r.w, name.1, 268., 24.), 24.), if lit { Colour::WHITE } else { t.ink }, Align::Left);
}
/// Draws a box (left, top, width, height from the middle of the picture) larger and turns that around the middle, `lean` degrees clockwise. mid: where
/// the middle comes to lie, css px: the pixels of the piece are those of the window.
fn turned((left, top, w0, h0): (f64, f64, f64, f64), lean: f64, mid: (f64, f64), k: f64, draw: &dyn Fn(&mut Canvas)) -> Piece {
    const FINE: f64 = 2.; // so many times larger it is drawn
    let one = k * FINE;
    // The middle lies on a corner of four pixels of the large picture, l and u away from its own corner.
    let (l, u) = ((-left * one).ceil(), (-top * one).ceil());
    let (w, h) = (((left + w0) * one).ceil() + l, ((top + h0) * one).ceil() + u);
    let from = render((w / one) as f32, (h / one) as f32, one as f32, |c| { c.translate((l / one) as f32, (u / one) as f32); draw(c) });
    let (s, co) = lean.to_radians().sin_cos();
    let (hx, hy) = (|x: f64, y: f64| x * co - y * s, |x: f64, y: f64| x * s + y * co);
    let all = [(left, top), (left + w0, top), (left, top + h0), (left + w0, top + h0)].map(|(x, y)| (hx(x, y), hy(x, y)));
    let low = |f: &dyn Fn(&(f64, f64)) -> f64| all.iter().map(f).fold(f64::MAX, f64::min);
    let high = |f: &dyn Fn(&(f64, f64)) -> f64| all.iter().map(f).fold(f64::MIN, f64::max);
    let (mx, my) = (mid.0 * k, mid.1 * k);
    let (x0, y0) = ((mx + low(&|p| p.0) * k).floor(), (my + low(&|p| p.1) * k).floor());
    let (tw, th) = (((mx + high(&|p| p.0) * k).ceil() - x0) as usize, ((my + high(&|p| p.1) * k).ceil() - y0) as usize);
    let (bits, fw, fh) = (from.bits(), from.w() as usize, from.h() as usize);
    let mut out = vec![0u8; tw * th * 4];
    let line = |y: usize, row: &mut [u8]| for (x, o) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let mut sum = [0f32; 4];
        for (sx, sy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
            let (px, py) = ((x0 + x as f64 + sx - mx) / k, (y0 + y as f64 + sy - my) / k);
            let (a0, v) = ((px * co + py * s) * one + l - 0.5, (py * co - px * s) * one + u - 0.5);
            if a0 < 0. || v < 0. { continue; }
            let (i, j) = (a0 as usize, v as usize);
            if i + 1 >= fw || j + 1 >= fh { continue; }
            let (a, b) = ((a0 - i as f64) as f32, (v - j as f64) as f32);
            let p = &bits[(j * fw + i) * 4..][..8]; let q = &bits[((j + 1) * fw + i) * 4..][..8];
            if p[3] | p[7] | q[3] | q[7] == 0 { continue; }
            for c in 0..4 { sum[c] += (p[c] as f32 * (1. - a) + p[c + 4] as f32 * a) * (1. - b) + (q[c] as f32 * (1. - a) + q[c + 4] as f32 * a) * b; }
        }
        for c in 0..4 { o[c] = (sum[c] / 4. + 0.5) as u8; }
    };
    let part = th.div_ceil(3).max(1);
    std::thread::scope(|t| { for (n, piece) in out.chunks_mut(part * tw * 4).enumerate() { let line = &line; t.spawn(move || for (y, row) in piece.chunks_exact_mut(tw * 4).enumerate() { line(n * part + y, row); }); } });
    Piece { image: Image::from_bgra(tw as u32, th as u32, out), x: (mx - x0) / k, y: (my - y0) / k }
}

/// Where in the room of the dock the mouse finds it. left, top: of the sheet.
pub fn parts(c: &Content, names: &[(String, f64)], left: f64, top: f64, w: f64, h: f64) -> Vec<CssRect> {
    match c {
        // A fan is mostly air: only its places take the mouse.
        Content::Fan { plan, around, .. } => plan.spots(around, &names.iter().map(|n| round(n.1)).collect::<Vec<_>>(), left, top),
        _ => vec![CssRect { x: left, y: top.floor(), w, h: h.ceil() }],
    }
}

/// The whole name of what is under the resting pointer, as `title` in the page.
struct Hint { text: String, tones: Names }
impl Face for Hint {
    type Msg = ();
    fn paint(&mut self, c: &mut Canvas, _: f64) -> bool {
        let r = c.part().inset(1.);
        self.tones.capsule(c, r, 5., Colour { a: 1., ..self.tones.ground });
        c.text(&self.text, &HINT, r.inset(1.), self.tones.ink, Align::Centre);
        false
    }
    fn input(&mut self, _: Input, _: &Sheet<()>) {}
    fn told(&mut self, _: (), _: &Sheet<()>) {}
}
const HINT: Font = Font::new(12., 400);
const HINT_MS: u32 = 600;
const TIMER: usize = 0x5e20;
impl Above {
    fn words(&self) -> Option<String> {
        let (s, spot) = (self.show.as_ref()?, self.over?);
        Some(match (&s.content, spot) {
            (Content::Card { wins, name, .. }, Spot::Go(i)) => { let w = &wins.get(i)?.w; if w.title.is_empty() { name.clone() } else { w.title.clone() } }
            (Content::Windows { all, .. }, Spot::Go(i)) => all.get(i)?.text.clone(),
            (Content::Stack { files, .. } | Content::Fan { files, .. }, Spot::Go(i)) => files.get(i)?.name.clone(),
            (_, Spot::Shut(_)) => "Close".into(), (_, Spot::Look(_)) => "Quick Look".into(), (_, Spot::More) => "Show All Windows".into(),
            _ => return None,
        })
    }
    /// The pointer is on something else now: the old words go, the new ones wait.
    fn hint_later(&mut self) {
        if let Some(h) = self.hint.take() { h.close(); }
        let Some((w, _)) = &self.s else { return };
        let h = Some(HWND(w.hwnd() as _));
        unsafe { if self.words().is_some() && !self.going { SetTimer(h, TIMER, HINT_MS, None); } else { let _ = KillTimer(h, TIMER); } }
    }
    fn show_hint(&mut self) {
        let (Some(text), Some(show), Some((w, _))) = (self.words(), &self.show, &self.s) else { return };
        let (tones, k, mut wide) = (show.tones, show.k, 0.);
        render(1., 1., k as f32, |c| wide = c.measure(&text, &HINT) as f64 + 16.);
        let (x, y) = vt_win::cursor();
        let look = Look2 { title: "Mac_into_pc hint", topmost: true, through: true, focusable: false, class: "MacIntoPcDockSheet" };
        let Ok(h) = w.beside(look, move |_| Hint { text, tones }) else { return };
        let px = |v: f64| round(v * k) as i32;
        h.place(x - px(wide.min(600.)) / 2, y + px(20.), px(wide.min(600.)), px(22.));
        h.show(true);
        self.hint = Some(h);
    }
}

/// Left, top, right and lower edge of its window in the room: with room for the shadow, and of a fan only as much as its names need.
pub fn room_for(c: &Content, parts: &[CssRect], left: f64, top: f64, w: f64, h: f64) -> (f64, f64, f64, f64) {
    if !matches!(c, Content::Fan { .. }) { return (left - MARGIN, top - MARGIN, left + w + MARGIN, top + h + MARGIN); }
    let all = parts.iter().fold((left + w / 2., top + h - 1., left + w / 2., top + h), |a, r| (a.0.min(r.x), a.1.min(r.y), a.2.max(r.x + r.w), a.3.max(r.y + r.h)));
    (all.0 - 16., all.1 - 16., all.2 + 16., all.3 + 24.)
}

impl Face for Above {
    type Msg = Say;
    fn names(&self) -> Vec<Name> { self.said() }
    fn act(&mut self, id: u64, a: Act, _: &Sheet<Say>) -> bool {
        let (Some(p), Some(s), Some((_, dock))) = (self.pressed(id).filter(|_| a == Act::Press), &self.show, &self.s) else { return true };
        dock.send(Msg::Picked(s.turn, s.id.clone(), p));
        true
    }
    fn message(&mut self, m: u32, w: usize, _: isize, s: &Sheet<Say>) -> Option<isize> {
        if m != WM_TIMER || w != TIMER { return None; }
        unsafe { let _ = KillTimer(Some(HWND(s.hwnd() as _)), TIMER); }
        self.show_hint();
        Some(0)
    }
    fn paint(&mut self, c: &mut Canvas, now: f64) -> bool {
        let more = self.draw(c, now);
        if self.gone(now) { if let Some((w, _)) = &self.s { w.close(); } return false; }
        more
    }
    fn input(&mut self, i: Input, s: &Sheet<Say>) {
        let turn = self.show.as_ref().map_or(0, |s| s.turn);
        let inside = !matches!(i, Input::Leave | Input::Lost);
        let Some(dock) = self.s.as_ref().map(|s| s.1.clone()) else { return };
        let was = self.over;
        if inside != self.inside { self.inside = inside; dock.send(Msg::OnSheet(inside)); }
        if let Some(p) = self.feel(i, vt_draw::now()) { let id = self.show.as_ref().map(|s| s.id.clone()).unwrap_or_default(); dock.send(Msg::Picked(turn, id, p)); }
        if self.over != was || matches!(i, Input::Down { .. }) { self.hint_later(); }
        s.redraw();
    }
    fn told(&mut self, m: Say, s: &Sheet<Say>) {
        let goes = matches!(m, Say::Go);
        let now = vt_draw::now();
        self.say(m, now);
        // Before its first picture, or that would show at full strength for a moment.
        s.alpha(self.seen.now(now));
        if goes { self.hint_later(); }
        s.redraw();
    }
}

/// What it says to a screen reader: the names of ui/dock.js.
impl Above {
    /// Everything that can be pressed: what it is, where in the window, and its name, in the order in which it is read.
    fn spots(&self) -> Vec<(Spot, R, String)> {
        let Some(s) = self.show.as_ref().filter(|_| !self.going) else { return vec![] };
        let (r, mut out) = (s.at, vec![]);
        match &s.content {
            Content::Card { name, wins, more, high, .. } => {
                for (i, w) in wins.iter().enumerate() {
                    let (b, text) = (R::new(r.x + 7. + i as f32 * 214., r.y + 7., 212., *high as f32 + 33.), if w.w.title.is_empty() { name } else { &w.w.title });
                    out.push((Spot::Go(i), b, format!("{text}{}", if w.w.minimized { ", minimized" } else { "" })));
                    out.push((Spot::Shut(i), R::new(b.x + 1., b.y + 1., 22., 22.), format!("Close {text}")));
                }
                if *more > 0 { out.push((Spot::More, more_at(wins.len(), *high).moved(r.x, r.y), format!("Show all {} windows", wins.len() + more))); }
            }
            Content::Windows { all, .. } => {
                // Only what is not scrolled away has a place.
                let seen = R::new(r.x, r.y + 32., r.w, r.h - 40.);
                for (i, w) in all.iter().enumerate() {
                    let b = R::new(r.x + 8., r.y + 32. + i as f32 * 28. - self.scroll, 312., 28.);
                    out.push((Spot::Go(i), b.cut(&seen), format!("{}{}", w.text, if w.front { ", in front" } else if w.low { ", minimized" } else { "" })));
                    out.push((Spot::Shut(i), R::new(b.right() + 4., b.y, 28., 28.).cut(&seen), format!("Close {}", w.text)));
                }
            }
            Content::Stack { files, high, .. } => {
                for (i, f) in files.iter().enumerate() {
                    let b = cell_at(i, *high).moved(r.x, r.y);
                    out.push((Spot::Go(i), b, f.name.clone()));
                    out.push((Spot::Look(i), R::new(b.right() - 28., b.y + 4., 22., 22.), format!("Preview {}", f.name)));
                }
                out.push((Spot::Whole, whole_at(r).moved(r.x, r.y), "Open in Finder".into()));
            }
            Content::Fan { plan, around, files, words } => {
                let (half, side) = (plan.size / 2., if plan.turned { 1. } else { -1. });
                for (i, p) in plan.places.iter().enumerate() {
                    let (sin, cos) = p.lean.to_radians().sin_cos();
                    let (mx, my) = (f64::from(r.x) + around.x + p.x, f64::from(r.y) + around.h + p.y);
                    // Around the middle of the picture; the place leans, its box does not.
                    let turned = |x: f64, y: f64, h: f64| at(mx + x * cos - y * sin - h, my + x * sin + y * cos - h, 2. * h, 2. * h);
                    let name = s.names.get(i).map_or(0., |n| n.1);
                    let b = turned(0., 0., half).with(&turned(side * (half + GAP + name - 12.), 0., 12.));
                    match files.get(i).filter(|_| i < plan.shown) {
                        Some(f) => { out.push((Spot::Go(i), b, f.name.clone())); out.push((Spot::Look(i), turned(7. - half, 7. - half, 11.), format!("Preview {}", f.name))); }
                        None => out.push((Spot::Go(i), b, words.clone())),
                    }
                }
            }
            Content::Note { undo, .. } => if *undo { out.push((Spot::Undo, undo_at(r).moved(r.x, r.y), "Undo".into())); },
        }
        out
    }
    fn said(&self) -> Vec<Name> {
        let Some(s) = self.show.as_ref().filter(|_| !self.going) else { return vec![] };
        let text = |id: u64, t: &str| Name::new(id, Role::Text, s.at.inset(12.), t);
        let mut out = vec![match &s.content {
            Content::Card { name, .. } => Name::window(Role::Group, format!("{name} windows")),
            Content::Windows { name, .. } => Name::window(Role::Menu, format!("{name} windows")),
            Content::Stack { .. } | Content::Fan { .. } => Name::window(Role::Menu, &s.name),
            Content::Note { text, .. } => Name::window(Role::Group, text),
        }];
        match &s.content {
            Content::Windows { name, .. } => out.push(Name { r: R::new(s.at.x + 17., s.at.y + 12., s.at.w - 34., 14.), ..text(2, name) }),
            Content::Stack { files, none, .. } if files.is_empty() => out.push(text(2, none)),
            Content::Note { text: t, .. } => out.push(text(2, t)),
            _ => {}
        }
        out.extend(self.spots().into_iter().map(|(p, r, t)| {
            let n = Name::new(number_of(p), Role::Button, r, t);
            match p { Spot::Shut(_) => n.help("Close"), Spot::Look(_) => n.help("Quick Look"), Spot::More => n.help("Show All Windows"), _ => n }
        }));
        out
    }
    /// What a press on the element with this number chooses.
    fn pressed(&self, id: u64) -> Option<Pick> { self.spots().into_iter().find(|p| number_of(p.0) == id).and_then(|p| self.chosen(p.0)) }
}
