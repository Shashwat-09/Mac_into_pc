//! The app switcher, drawn: ui/switcher.js and ui/switcher.css without a browser. The keys never come here, app/src/switcher.rs hears them and
//! says what is chosen; this file draws that and tells it what the pointer does. The window is there only while it is used (`Lent`).
use std::{collections::HashMap, sync::atomic::{AtomicUsize, Ordering::SeqCst}, time::Duration};
use tauri::AppHandle;
use vt_draw::{number_of, render, Act, Align, Canvas, Colour, Face, Font, Image, Input, Look2, Name, Role, Sheet, R};
use vt_win::Rect;
use windows::Win32::UI::WindowsAndMessaging::WM_MOUSEHWHEEL;

use super::{hud::{asked::Forced, framed, glass::{self, Ground, Pane, Wish}, hair, lent::Lent, spoken}, pics};
use crate::backdrop;

/// app/src/switcher.rs starts this part: it has the switch of the settings.
pub fn start(_app: &AppHandle) {}

/// What lies behind stays easy to recognise, as on the Mac: only so soft, css px.
const SOFT: f32 = 2.;
/// Css px, as in ui/switcher.css. Beside and over the sheet: room for its shadow. The line with the name is under the icons.
const BESIDE: f32 = 30.;
const ABOVE: f32 = 16.;
const UNDER: f32 = 22.;
const NARROW: f32 = 176.;
/// The corners of the sheet, of its height, and those of the frame, of the picture of an icon. Measured on a Mac: 57 of 173, 35 around 104.
const ROUND: f32 = 0.328;
const FRAME: f32 = 0.275;
/// Of a picture of 128 so much is the tile that one sees.
const TILE: f32 = 103. / 128.;
/// Where the row goes on beyond the sheet it fades from here to there; so much of the neighbours is to be seen.
const FADE: (f32, f32) = (8., 36.);
const NEXT: f32 = 44.;
/// `font-weight: 600` in the 13 px of the pages.
const NAME: Font = Font::new(13., 600);

/// What app/src/switcher.rs says. The sizes in css px. It comes before the sheet is `open`, so that the icons can be fetched meanwhile.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row { pub open: bool, pub at: usize, pub apps: Vec<One>, pub icon: f32, pub gap: f32, pub side: f32, pub over: f32 }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct One { pub name: String, pub target: String }

impl Row {
    fn long(&self) -> f32 { let n = self.apps.len() as f32; n * self.icon + (n - 1.).max(0.) * self.gap + 2. * self.side }
    /// Where the sheet is in a window so wide.
    fn sheet(&self, wide: f32) -> R {
        let room = wide - 2. * BESIDE;
        let w = self.long().max(NARROW).min(room);
        R::new(BESIDE + (room - w) / 2., ABOVE, w, self.over + self.icon + UNDER)
    }
}

/// An icon on its way, there, or not to be had: then its app has a letter on a tile.
enum Pic { Asked, There(Image), None }

struct Strip {
    row: Row, wide: f32, scale: f32, scroll: f32, icons: HashMap<String, Pic>,
    pane: Pane, ground: Option<Ground>, forced: Option<Forced>, wish: Wish, laid: R,
    /// Where the pointer was, and whether it has really moved since the sheet came; and the app on which the button went down.
    from: Option<(f32, f32, bool)>, down: Option<usize>,
}

impl Strip {
    fn new() -> Strip {
        let wish = Wish { dark: Some(true), skin: crate::settings::Skin::Solid, usual: true, amount: 0.5 };
        Strip { row: Row::default(), wide: 0., scale: 1., scroll: 0., icons: HashMap::new(), pane: glass::clear_pane(None, R::default(), R::default(), 0., 1., &wish), ground: None, forced: None, wish, laid: R::default(), from: None, down: None }
    }
    /// What the frame of a contrast theme takes from the inside.
    fn edge(&self) -> f32 { if self.forced.is_some() { hair(self.scale) } else { 0. } }
    /// The box of the row, which cuts it off.
    fn port(&self) -> R { let (s, e) = (self.row.sheet(self.wide), self.edge()); R::new(s.x + e, s.y + e + self.row.over, s.w - 2. * e, self.row.icon) }
    fn most(&self) -> f32 { (self.row.long() - self.port().w).max(0.) }
    fn cell(&self, i: usize) -> R {
        let (p, r) = (self.port(), &self.row);
        let spare = (p.w - r.long()).max(0.) / 2.;
        R::new(p.x + spare + r.side - self.scroll + i as f32 * (r.icon + r.gap), p.y, r.icon, r.icon)
    }
    fn hit(&self, x: f32, y: f32) -> Option<usize> { if self.port().has(x, y) { (0..self.row.apps.len()).find(|i| self.cell(*i).has(x, y)) } else { None } }

    /// The glass of an opening, made elsewhere.
    fn lay(&mut self, b: Behind) {
        if b.scale != self.scale { self.icons.clear(); }
        (self.wide, self.scale, self.pane, self.ground, self.forced, self.wish, self.laid) = (b.wide, b.scale, b.pane, b.ground, b.forced, b.wish, b.sheet);
    }
    /// Something changed. What to say.
    fn told(&mut self, row: Row) -> Option<String> {
        let opens = row.open && !self.row.open;
        if row.icon != self.row.icon { self.icons.clear(); } // another size: sharp again
        let was = self.chosen().map(|a| a.name.clone()).filter(|_| !opens);
        self.row = row;
        // After closing there are none: then they stay for the next opening, or go with the window.
        if !self.row.apps.is_empty() { self.icons.retain(|t, _| self.row.apps.iter().any(|a| a.target == *t)); }
        if !self.row.open { (self.from, self.down) = (None, None); return None; }
        if opens { (self.from, self.down, self.scroll) = (None, None, 0.); }
        self.choose(self.row.at);
        // The window stays as it is while the sheet in it gets narrower: what lies behind does not move with it.
        if self.row.sheet(self.wide) != self.laid { self.glaze(); }
        self.chosen().map(|a| a.name.clone()).filter(|n| Some(n) != was.as_ref())
    }
    /// The apps, as the page called them. The keys are heard elsewhere, and which one they choose is spoken: so none of them says that it has the keys.
    fn names(&self) -> Vec<Name> {
        let mut out = vec![Name::window(Role::List, "Open apps")];
        if self.row.open { out.extend(self.row.apps.iter().enumerate().map(|(i, a)| Name::new(number_of((i, &a.target)), Role::Item, self.cell(i).cut(&self.port()), &a.name).chosen(i == self.row.at))); }
        out
    }
    fn chosen(&self) -> Option<&One> { self.row.apps.get(self.row.at) }
    /// The chosen one comes into sight, and something of its neighbours.
    fn choose(&mut self, at: usize) {
        self.row.at = at;
        let (port, most) = (self.port().w, self.most());
        let left = self.row.side + at as f32 * (self.row.icon + self.row.gap) - NEXT;
        let right = left + self.row.icon + 2. * NEXT;
        if left < self.scroll && right < self.scroll + port { self.scroll = left; } else if right > self.scroll + port && left > self.scroll { self.scroll = right - port; }
        self.scroll = self.scroll.clamp(0., most);
    }
    fn dress(&mut self, w: Wish) { (self.wish, self.forced) = (w, Forced::now()); self.glaze(); }
    fn glaze(&mut self) {
        self.laid = self.row.sheet(self.wide);
        self.pane = glaze(self.ground.as_ref(), self.laid, self.scale, &self.wish);
    }
    /// The icons that nobody has asked for yet.
    fn wanted(&mut self) -> Vec<String> {
        let new: Vec<String> = self.row.apps.iter().map(|a| a.target.clone()).filter(|t| !t.is_empty() && !self.icons.contains_key(t)).collect();
        for t in &new { self.icons.insert(t.clone(), Pic::Asked); }
        new
    }

    /// The pointer: which app it chose, and whether that one is to open now. The sheet comes up under a pointer that lies still, and the row moves
    /// under it: only a pointer that really moves chooses.
    fn feel(&mut self, i: Input) -> Option<(usize, bool)> {
        if !self.row.open { return None; }
        match i {
            Input::Move { x, y } => {
                let f = self.from.get_or_insert((x, y, false));
                f.2 |= (x - f.0).hypot(y - f.1) >= 3.;
                if !f.2 || (f.0, f.1) == (x, y) { return None; }
                (f.0, f.1) = (x, y);
                let at = self.hit(x, y).filter(|i| *i != self.row.at)?;
                self.choose(at);
                Some((at, false))
            }
            Input::Down { x, y, button: 0, .. } => { self.down = self.hit(x, y); None }
            Input::Up { x, y, button: 0 } => {
                let at = self.down.take().filter(|d| self.hit(x, y) == Some(*d))?;
                self.choose(at);
                Some((at, true))
            }
            Input::Lost => { self.down = None; None }
            Input::Wheel { x, y, by } => { if self.port().has(x, y) { self.roll(by); } None }
            _ => None,
        }
    }
    /// So many steps of the wheel; the browser goes 100 px with each.
    fn roll(&mut self, by: f32) { self.scroll = (self.scroll + by * 100.).clamp(0., self.most()); }

    // ---------- drawing ----------
    /// Draws once for nobody, before the sheet is wanted: the shade and the first word take some ms the first time.
    fn warm(&mut self) {
        let wide = std::mem::replace(&mut self.wide, self.row.long().max(NARROW) + 2. * BESIDE);
        self.row.open = true;
        render(self.wide.min(1000.), ABOVE + self.row.sheet(self.wide).h, self.scale, |c| self.draw(c));
        (self.row.open, self.wide) = (false, wide);
    }
    fn draw(&self, c: &mut Canvas) { if let Some(word) = self.under(c) { self.name(c, word); } }
    /// All but the letters of the name. Where that stands.
    fn under(&self, c: &mut Canvas) -> Option<R> {
        let r = &self.row;
        if !r.open || r.apps.is_empty() { return None; }
        let (sheet, port, dark) = (r.sheet(self.wide), self.port(), self.pane.dark());
        let radius = sheet.h * ROUND;
        match (&self.forced, &self.pane.glass) {
            (Some(f), _) => framed(c, sheet, radius, f),
            // No shade: that of the Mac has none.
            (None, Some(g)) => { c.save(); c.crisp(true); c.image(g, sheet, 1.); c.restore(); }
            _ => glass::lay(c, sheet, radius, &self.pane),
        }
        // A few px too many are a border or a rounding, no icon.
        let (left, right) = (self.scroll > 8., self.most() - self.scroll > 8.);
        let (l, w) = (if left { FADE.0 } else { 0. }, if right { FADE.0 } else { 0. });
        c.save();
        c.crisp(true);
        c.clip(R::new(port.x + l, port.y, port.w - l - w, port.h), 0.);
        for (i, a) in r.apps.iter().enumerate() {
            let cell = self.cell(i);
            if !cell.meets(&port) { continue; }
            // The frame lies a little inside the picture, whose tile has room around it.
            let frame = cell.inset(r.icon / 32.);
            if i == r.at {
                match &self.forced {
                    Some(f) => c.stroke(frame, r.icon * FRAME, 3., f.highlight),
                    None => c.fill(frame, r.icon * FRAME, if dark { Colour::WHITE.a(0.2) } else { Colour::BLACK.a(0.25) }),
                }
            }
            match self.icons.get(&a.target) {
                Some(Pic::There(p)) => c.image(p, within(p, cell), 1.),
                Some(Pic::Asked) if !a.target.is_empty() => {}
                _ => letter(c, &a.name, cell),
            }
        }
        if left { self.fade(c, sheet, port, true); }
        if right { self.fade(c, sheet, port, false); }
        c.restore();
        let word = self.word(c, sheet, port)?;
        self.veil(c, sheet, word);
        Some(word)
    }
    /// The end of the row where it goes on: the ground of the sheet comes back over the icons, more and more toward the edge.
    fn fade(&self, c: &mut Canvas, sheet: R, port: R, left: bool) {
        let one = 1. / self.scale;
        let begin = c.snap(port);
        for i in 0..((FADE.1 - FADE.0) * self.scale).ceil() as i32 {
            let far = FADE.0 + i as f32 * one;
            let there = ((far + one / 2. - FADE.0) / (FADE.1 - FADE.0)).clamp(0., 1.);
            let strip = R::new(if left { begin.x + far } else { begin.right() - far - one }, port.y, one, port.h);
            match (&self.forced, &self.pane.glass) {
                (None, Some(g)) => { let whole = c.snap(sheet); c.image_window(g, whole, strip, 0., 1. - there) }
                (f, _) => c.fill(strip, 0., f.map_or(if self.pane.dark() { Colour::hex(0x1e1e1e) } else { Colour::WHITE }, |f| f.canvas).a(1. - there)),
            }
        }
    }
    /// Where the name stands: in the middle under its icon, but never over the round corners of the sheet.
    fn word(&self, c: &Canvas, sheet: R, port: R) -> Option<R> {
        let a = self.chosen()?;
        let (most, edge) = (sheet.w - sheet.h * ROUND, sheet.h * ROUND / 2.);
        let w = c.measure(&a.name, &NAME).min(most).round();
        let cell = self.cell(self.row.at);
        let x = (cell.x - sheet.x + (cell.w - w) / 2.).min(sheet.w - w - edge).max(edge);
        Some(R::new(port.x + (x + 0.5).floor(), port.bottom(), w, 16.))
    }
    /// The glass is as clear as on the Mac, so a window behind it can end right under the name. Then it gets some shade (or light) of its own there,
    /// only as much as it takes to read it.
    fn veil(&self, c: &mut Canvas, sheet: R, word: R) {
        let Some(g) = self.pane.glass.as_ref().filter(|_| self.forced.is_none()) else { return };
        let n = |v: f32| (v * self.scale).max(0.) as u32;
        let k = glass::veil(g, n(word.x - sheet.x - 1.), n(word.y - sheet.y - 1.), n(word.w + 2.), n(word.h + 2.), self.pane.dark());
        if k <= 0. { return; }
        // One in the other, so that its edge is soft; under the word itself lie all of them.
        const PIECES: usize = 8;
        let one = (if self.pane.dark() { Colour::BLACK } else { Colour::WHITE }).a(1. - (1. - k.min(0.99)).powf(1. / PIECES as f32));
        for i in 0..PIECES { let out = 0.5 + i as f32 * 0.8; c.fill(word.inset(-out), 7. + out, one); }
    }
    fn name(&self, c: &mut Canvas, word: R) {
        let Some(a) = self.chosen() else { return };
        let ink = self.forced.map_or(self.pane.ink(), |f| f.text);
        c.text(&a.name, &NAME, R { w: word.w + 1., ..word }, ink, Align::Left);
    }
}

fn glaze(g: Option<&Ground>, sheet: R, scale: f32, wish: &Wish) -> Pane {
    // On the pixels on which it will lie, or its upper edge would be half there. (The page rounds to css px and squeezes.)
    let near = |v: f32| (v * scale + 0.5).floor() / scale;
    let (x, y) = (near(sheet.x), near(sheet.y));
    // The names stand between the round corners, in the 16 px under the icons.
    let line = R::new(sheet.x + sheet.h * ROUND / 2., sheet.bottom() - UNDER, sheet.w - sheet.h * ROUND, 16.);
    glass::clear_pane(g, R::new(x, y, near(sheet.right()) - x, near(sheet.bottom()) - y), line, sheet.h * ROUND, scale, wish)
}
/// `object-fit: contain`
fn within(i: &Image, r: R) -> R {
    let (w, h) = (i.w() as f32, i.h() as f32);
    let k = (r.w / w).min(r.h / h);
    R::new(r.x + (r.w - w * k) / 2., r.y + (r.h - h * k) / 2., w * k, h * k)
}
/// An app without an icon: its first letter on a tile.
fn letter(c: &mut Canvas, name: &str, cell: R) {
    let t = cell.inset(cell.w * (1. - TILE) / 2.);
    c.gradient(t, t.w * 0.225, 180., &[(0., Colour::hex(0xa2a2a8)), (1., Colour::hex(0x6c6c72))]);
    let first = name.trim().chars().next().map_or("?".into(), |l| l.to_uppercase().to_string());
    c.text(&first, &Font::new(cell.w * 0.4, 600), t, Colour::WHITE, Align::Centre);
}

// ---------- its window ----------
pub struct Behind { wide: f32, scale: f32, pane: Pane, ground: Option<Ground>, forced: Option<Forced>, wish: Wish, sheet: R }
pub enum Msg { Behind(Box<Behind>), Row(Row), Icon { target: String, size: u32, picture: Option<Image> }, Dress(Wish), Anew }

static WINDOW: Lent<Msg> = Lent::new("switcher");
const LOOK: Look2 = Look2 { title: "Mac_into_pc app switcher", topmost: true, through: false, focusable: false, class: "MacIntoPcSwitcher" };
/// Icons that were asked for and have not come.
static COMING: AtomicUsize = AtomicUsize::new(0);
struct Coming;
impl Coming { fn new() -> Coming { COMING.fetch_add(1, SeqCst); Coming } }
impl Drop for Coming { fn drop(&mut self) { COMING.fetch_sub(1, SeqCst); } }

struct Drawn { s: Strip, app: AppHandle }
impl Drawn {
    fn fetch(&self, targets: Vec<String>) {
        let size = ((self.s.row.icon * self.s.scale).round() as u32).clamp(16, 1024);
        for target in targets {
            let (coming, t) = (Coming::new(), target.clone());
            pics::icon_later(&self.app, &t, size, None, move |i| {
                WINDOW.tell(Msg::Icon { target, size, picture: i.and_then(|i| Image::decode(&i.data)) });
                drop(coming);
            });
        }
    }
}
impl Face for Drawn {
    type Msg = Msg;
    fn paint(&mut self, c: &mut Canvas, _: f64) -> bool { self.s.draw(c); false }
    fn names(&self) -> Vec<Name> { self.s.names() }
    fn act(&mut self, id: u64, a: Act, s: &Sheet<Msg>) -> bool {
        let Some(at) = self.s.row.apps.iter().enumerate().position(|(i, p)| number_of((i, &p.target)) == id).filter(|_| self.s.row.open && a != Act::Menu) else { return true };
        self.s.choose(at);
        s.redraw();
        let (app, target) = (self.app.clone(), self.s.row.apps[at].target.clone());
        crate::background::aside(move || crate::switcher::pick(&app, at, Some(&target), a == Act::Press));
        true
    }
    fn input(&mut self, i: Input, s: &Sheet<Msg>) {
        let (was, scroll) = (self.s.row.at, self.s.scroll);
        let picked = self.s.feel(i);
        if (was, scroll) != (self.s.row.at, self.s.scroll) { s.redraw(); }
        let Some((at, go)) = picked else { return };
        if at != was { if let Some(a) = self.s.chosen() { spoken::say(s.hwnd(), &a.name); } }
        let (app, target) = (self.app.clone(), self.s.chosen().map(|a| a.target.clone()));
        crate::background::aside(move || crate::switcher::pick(&app, at, target.as_deref(), go));
    }
    fn told(&mut self, m: Msg, s: &Sheet<Msg>) {
        match m {
            Msg::Behind(b) => self.s.lay(*b),
            Msg::Row(r) => {
                if let Some(name) = self.s.told(r) { spoken::say(s.hwnd(), &name); }
                let new = self.s.wanted();
                self.fetch(new);
                if !self.s.row.open { if !self.s.row.apps.is_empty() { self.s.warm(); } return; }
            }
            Msg::Icon { target, size, picture } => {
                // One of another size came too late.
                if size != ((self.s.row.icon * self.s.scale).round() as u32).clamp(16, 1024) { return; }
                if let Some(p) = self.s.icons.get_mut(&target) { *p = picture.map_or(Pic::None, Pic::There); }
            }
            Msg::Dress(w) => self.s.dress(w),
            Msg::Anew => return self.fetch(self.s.icons.keys().cloned().collect()),
        }
        s.redraw();
    }
    fn message(&mut self, m: u32, w: usize, _: isize, s: &Sheet<Msg>) -> Option<isize> {
        if m != WM_MOUSEHWHEEL || !self.s.row.open { return None; }
        self.s.roll((w >> 16) as i16 as f32 / 120.);
        s.redraw();
        Some(0)
    }
}

/// The window, still hidden: made while the first key is held, so that the icons can come. From a worker thread.
pub fn ready(app: &AppHandle, k: f64) -> Result<(), String> {
    let app = app.clone();
    WINDOW.take(|| vt_draw::open(LOOK, move |_| Drawn { s: Strip { scale: k as f32, ..Strip::new() }, app })).map(|_| ())
}
/// What the sheet lies on: `look` is what its glass sees, `window` the sheet with the room for its shadow, both on the screen. From a worker
/// thread. Nothing shows yet.
pub fn lay(app: &AppHandle, look: Rect, window: Rect, k: f64, row: &Row) -> Result<(), String> {
    ready(app, k)?;
    let (wish, wide, scale) = (Wish::of(app), (window.w as f64 / k) as f32, k as f32);
    let sheet = row.sheet(wide);
    let g = if wish.skin == crate::settings::Skin::Solid { None } else { backdrop::take(app, "switcher", look, window, k).and_then(|g| Ground::soft_of(app, &g, 0., 0., SOFT)) };
    backdrop::drop_shot(app, "switcher");
    let pane = glaze(g.as_ref(), sheet, scale, &wish);
    WINDOW.tell(Msg::Behind(Box::new(Behind { wide, scale, pane, ground: g, forced: Forced::now(), wish, sheet })));
    if let Some(s) = WINDOW.there() { s.place(window.x, window.y, window.w, window.h); }
    Ok(())
}
pub fn tell(r: Row) { WINDOW.tell(Msg::Row(r)); }
/// A sheet without an icon is better than a late one: it waits for them only for a moment.
pub fn icons_soon() { for _ in 0..10 { if COMING.load(SeqCst) == 0 { return; } std::thread::sleep(Duration::from_millis(4)); } }
pub fn show() { WINDOW.show(); }
/// It is there at once and gone at once: whoever switches apps is in a hurry.
pub fn hide() { WINDOW.hide(); }
/// The settings (`icons`: they may have another style now) or the light of the desktop have changed.
pub fn dress(app: &AppHandle, icons: bool) {
    if WINDOW.there().is_none() { return; }
    let app = app.clone();
    crate::background::aside(move || { if icons { WINDOW.tell(Msg::Anew); } WINDOW.tell(Msg::Dress(Wish::of(&app))); });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::hud::tests::{over, Case};
    use std::time::Instant;

    fn row(names: &[&str], at: usize) -> Row {
        Row { open: true, at, apps: names.iter().map(|n| One { name: n.to_string(), target: format!("C:\\{n}.exe") }).collect(), icon: 128., gap: 6., side: 24., over: 23. }
    }
    /// Open, in a window as wide as it needs.
    fn open(r: Row) -> Strip {
        let mut s = Strip { wide: r.long().max(NARROW) + 2. * BESIDE, ..Strip::new() };
        s.told(r);
        s
    }
    fn mouse(x: f32, y: f32) -> Input { Input::Move { x, y } }
    fn down(x: f32, y: f32) -> Input { Input::Down { x, y, button: 0, double: false, ctrl: false, shift: false } }
    fn up(x: f32, y: f32) -> Input { Input::Up { x, y, button: 0 } }

    #[test]
    fn where_everything_is() {
        let s = open(row(&["a", "b", "c"], 1));
        assert_eq!((s.row.sheet(s.wide), s.port()), (R::new(30., 16., 444., 173.), R::new(30., 39., 444., 128.)), "as measured on a Mac");
        assert_eq!((s.cell(0).x, s.cell(1).x, s.cell(2).right()), (54., 188., 450.));
        assert_eq!((s.hit(54., 39.), s.hit(183., 60.), s.hit(188., 166.), s.hit(188., 167.)), (Some(0), None, Some(1), None));
        assert_eq!(open(row(&["a"], 0)).row.sheet(236.), R::new(30., 16., 176., 173.));
        // An app closed: the sheet gets narrower in the middle of the window that stays.
        assert_eq!(row(&["a", "b"], 0).sheet(504.), R::new(97., 16., 310., 173.));
    }

    #[test]
    fn a_pointer_that_lies_still_chooses_nothing() {
        let mut s = open(row(&["a", "b", "c"], 0));
        assert_eq!(s.feel(mouse(200., 100.)), None, "the sheet came up under it");
        assert_eq!(s.feel(mouse(202., 100.)), None, "a tremble");
        assert_eq!(s.feel(mouse(203., 100.)), Some((1, false)));
        assert_eq!((s.row.at, s.feel(mouse(204., 100.))), (1, None), "chosen already");
        assert_eq!(s.feel(mouse(185., 100.)), None, "between two: the last one stays");
        assert_eq!((s.feel(mouse(400., 100.)), s.row.at), (Some((2, false)), 2));
        // Closed and opened again: it has to move anew.
        s.told(Row { open: false, ..Row::default() });
        assert_eq!(s.feel(mouse(60., 100.)), None);
        s.told(row(&["a", "b", "c"], 1));
        assert_eq!((s.feel(mouse(60., 100.)), s.row.at), (None, 1));
    }

    #[test]
    fn a_click_opens_what_it_hits() {
        let mut s = open(row(&["a", "b", "c"], 0));
        assert_eq!((s.feel(down(200., 100.)), s.feel(up(205., 100.))), (None, Some((1, true))));
        s.feel(down(200., 100.));
        assert_eq!(s.feel(up(400., 100.)), None, "let go on another one");
        assert_eq!(s.feel(up(400., 100.)), None, "never pressed");
        s.feel(down(200., 100.));
        s.feel(Input::Lost);
        assert_eq!(s.feel(up(200., 100.)), None);
        assert_eq!((s.feel(Input::Down { x: 200., y: 100., button: 2, double: false, ctrl: false, shift: false }), s.feel(up(200., 100.))), (None, None), "the right button does nothing");
    }

    #[test]
    fn a_long_row_scrolls_so_that_the_neighbours_are_seen_too() {
        let names: Vec<String> = (0..30).map(|i| i.to_string()).collect();
        let small = |at| Row { icon: 40., gap: 1.5, side: 7.5, over: 7., ..row(&names.iter().map(|n| n.as_str()).collect::<Vec<_>>(), at) };
        let mut s = Strip { wide: 900., ..Strip::new() };
        s.told(small(0));
        assert_eq!((s.port().w, s.most(), s.scroll), (840., 418.5, 0.));
        s.told(small(19));
        assert_eq!(s.scroll, 7.5 + 19. * 41.5 + 84. - 840., "the next one can be seen");
        s.told(small(18));
        assert_eq!(s.scroll, 40., "it was in sight: nothing moves");
        s.told(small(29));
        assert_eq!(s.scroll, 418.5, "the end, and no further");
        s.told(small(1));
        assert_eq!(s.scroll, 5.);
        s.told(small(0));
        assert_eq!(s.scroll, 0.);
        s.feel(Input::Wheel { x: 100., y: 30., by: 1.5 });
        assert_eq!(s.scroll, 150.);
        s.feel(Input::Wheel { x: 100., y: 3., by: 1. });
        assert_eq!(s.scroll, 150., "beside the row");
        s.roll(-9.);
        assert_eq!(s.scroll, 0.);
        s.feel(Input::Wheel { x: 100., y: 30., by: 1. });
        s.told(Row { open: false, ..Row::default() });
        s.told(small(0));
        assert_eq!(s.scroll, 0., "a new opening begins at its beginning");
    }

    #[test]
    fn every_icon_is_asked_for_once_and_the_name_is_said_when_it_changes() {
        let mut s = Strip { wide: 906., ..Strip::new() };
        let early = Row { open: false, ..row(&["Word", "Mail"], 1) };
        assert_eq!((s.told(early.clone()), s.wanted().len(), s.wanted().len()), (None, 2, 0), "before the sheet is open");
        assert_eq!(s.told(row(&["Word", "Mail"], 1)).as_deref(), Some("Mail"));
        assert_eq!((s.told(row(&["Word", "Mail"], 1)), s.told(row(&["Word", "Mail"], 0)).as_deref()), (None, Some("Word")));
        s.told(row(&["Word", "Notes"], 0));
        assert_eq!((s.wanted(), s.icons.len()), (vec!["C:\\Notes.exe".to_string()], 2), "what closed is forgotten");
        s.told(Row { apps: vec![One { name: "x".into(), target: String::new() }], ..row(&[], 0) });
        assert!(s.wanted().is_empty(), "no target: a letter");
        s.told(Row { icon: 90., ..row(&["Word"], 0) });
        assert_eq!(s.wanted().len(), 1, "another size: sharp again");
        s.told(Row { open: false, icon: 90., ..Row::default() });
        assert_eq!(s.icons.len(), 1, "kept for the next opening");
    }

    #[test]
    fn nothing_is_drawn_while_it_is_closed() {
        let mut s = open(row(&["a"], 0));
        let seen = |s: &Strip| render(236., 233., 1., |c| s.draw(c)).bits().iter().any(|b| *b != 0);
        assert!(seen(&s));
        s.told(Row { open: false, ..row(&["a"], 0) });
        assert!(!seen(&s));
        let wide = s.wide;
        s.warm();
        assert!(!seen(&s) && s.wide == wide, "warming up opens nothing");
    }

    // ---------- over what a screen can show ----------
    const GROUNDS: [&str; 4] = ["white", "dark", "colours", "mac"];
    /// What lies behind a window of `w` x 233 and 48 around it, `k` pixels for one css px. "mac": drawn anew after what lay behind the switcher in a
    /// picture of a Mac, of which 1 px is 1.1 css px; there the middle of the sheet is at 638.5 and its upper edge at 330.3.
    fn scene(what: &str, w: f32, k: f32) -> Image {
        let grey = |v: u8| Colour::rgb(v, v, v);
        render(w + 96., 233. + 96., k, |c| {
            let all = R::new(0., 0., w + 96., 329.);
            match what {
                "white" => c.fill(all, 0., Colour::WHITE),
                "dark" => {
                    c.fill(all, 0., Colour::rgb(22, 24, 29));
                    for i in 0..18 { for j in 0..(w / 60.) as i32 { if (i * 7 + j * 5) % 3 > 0 { c.fill(R::new(20. + j as f32 * 60., 10. + i as f32 * 18., 48., 6.), 2., Colour::rgb(150, 160, 175)); } } }
                }
                "colours" => {
                    c.gradient(all, 0., 115., &[(0., Colour::rgb(255, 196, 60)), (0.3, Colour::rgb(235, 60, 90)), (0.55, Colour::rgb(90, 40, 170)), (0.8, Colour::rgb(20, 150, 200)), (1., Colour::rgb(190, 240, 120))]);
                    for i in 0..(w / 45.) as i32 { let r = 14. + (i * 37 % 40) as f32; c.fill(R::new(i as f32 * 47., (i * 83 % 260) as f32, 2. * r, 2. * r), r, [Colour::WHITE, Colour::rgb(20, 20, 30), Colour::rgb(40, 200, 90), Colour::rgb(250, 230, 80)][i as usize % 4].a(0.85)); }
                }
                _ => {
                    let at = |l: f32, t: f32, r: f32, b: f32| R::new((l - 638.5) * 1.1 + w / 2. + 48., (t - 330.3) * 1.1 + 64., (r - l) * 1.1, (b - t) * 1.1);
                    c.fill(all, 0., Colour::WHITE);
                    c.fill(at(200., 200., 435., 700.), 0., grey(242));
                    for (x, blue) in [(466., true), (618., false), (771., true), (923., true)] { for y in [311., 487.] {
                        let (back, up, low) = if blue { ((96, 168, 216), (138, 203, 244), (104, 176, 220)) } else { ((70, 160, 66), (130, 208, 122), (92, 186, 84)) };
                        let rgb = |c: (u8, u8, u8)| Colour::rgb(c.0, c.1, c.2);
                        c.fill(at(x, y, x + 108., y + 60.), 6., rgb(back));
                        c.fill(at(x + 4., y + 9., x + 104., y + 60.), 3., Colour::WHITE);
                        c.gradient(at(x, y + 16., x + 108., y + 87.), 6., 180., &[(0., rgb(up)), (1., rgb(low))]);
                        c.stroke(at(x + 31., y + 36., x + 77., y + 72.), 6., 3., rgb(back).a(0.7));
                    } }
                    c.fill(at(676., 426., 708., 433.), 2., grey(70)); // the name of a folder
                    c.gradient(at(735., 411., 772., 726.), 0., 90., &[(0., Colour::BLACK.a(0.)), (1., Colour::BLACK.a(0.17))]);
                    c.fill(at(772., 382., 1254., 726.), 10., Colour::rgb(44, 50, 61));
                    c.fill(at(772., 382., 1254., 411.), 0., Colour::WHITE);
                    for (x, of) in [(800., Colour::rgb(245, 180, 60)), (822., Colour::rgb(80, 200, 60))] { c.fill(at(x - 6., 391., x + 6., 403.), 6.6, of); }
                    for (y, to) in [(421., 1048.), (434., 1005.)] { let mut x = 781.; while x < to { c.fill(at(x, y, x + 5., y + 8.), 1., grey(215)); x += 7.3; } }
                }
            }
        })
    }
    /// The strip over it, with drawn tiles. As the app does it: the picture behind is half as large as the screen.
    fn strip(names: &[&str], at: usize, wide: f32, behind: &Image, scale: f32, wish: Wish) -> Strip {
        let much = ((wide - 60.) / (names.len() as f32 * 134. - 6. + 48.)).clamp(40. / 128., 1.);
        let whole = |v: f32| (v * much * scale + 1e-4).floor() / scale;
        let r = Row { icon: whole(128.), gap: whole(6.), side: whole(24.), over: whole(23.), ..row(names, at) };
        let ground = Ground::soft_image(&behind.scaled(behind.w() / 2, behind.h() / 2), R::new(-48., -48., wide + 96., 329.), SOFT);
        let mut s = Strip { wide, scale, wish, ground, ..Strip::new() };
        s.told(r.clone());
        for (i, a) in r.apps.iter().enumerate() {
            let of = [(28, 28, 30), (70, 170, 250), (142, 142, 147), (245, 245, 247), (235, 80, 70), (60, 190, 90), (250, 170, 40)][i % 7];
            s.icons.insert(a.target.clone(), Pic::There(render(r.icon, r.icon, scale, |c| {
                let t = R::new(0., 0., r.icon, r.icon).inset(r.icon * (1. - TILE) / 2.);
                c.fill(t, t.w * 0.225, Colour::rgb(of.0, of.1, of.2));
                c.text(&a.name[..1], &Font::new(t.w * 0.5, 600), t, if i % 7 == 3 { Colour::rgb(40, 40, 50) } else { Colour::WHITE }, Align::Centre);
            })));
        }
        s
    }
    const MANY: [&str; 24] = ["Terminal", "Finder", "Settings", "Word", "Spotify", "Revit", "Mail", "Calendar", "Notes", "Photos", "Figma", "Slack", "Excel", "Music", "Maps", "Zoom", "Paint", "Clock", "Weather", "Blender", "AutoCAD", "SketchUp", "Discord", "Teams"];
    fn wide(n: usize) -> f32 { (n as f32 * 134. - 6. + 48. + 60.).min(1627. + 60.) }
    fn like(dark: Option<bool>) -> Wish { Wish { dark, skin: crate::settings::Skin::Glass, usual: true, amount: 0.55 } }
    /// The contrast of the name with what is under it: that of its worst fiftieth, and the median.
    fn readable(s: &Strip) -> (f64, f64) {
        let mut word = None;
        let i = render(s.wide, 233., s.scale, |c| word = s.under(c));
        let (w, ink) = (word.unwrap(), if s.pane.dark() { [255.; 3] } else { [21., 20., 26.] });
        let n = |v: f32| (v * s.scale) as u32;
        let mut all: Vec<f64> = (n(w.y)..n(w.bottom())).flat_map(|y| (n(w.x)..n(w.right())).map(move |x| (x, y))).map(|(x, y)| { let p = i.pixel(x, y); glass::contrast([p[0] as f64, p[1] as f64, p[2] as f64], ink) }).collect();
        all.sort_by(f64::total_cmp);
        (all[all.len() / 50], all[all.len() / 2])
    }

    #[test]
    fn the_name_can_be_read_over_everything() {
        for what in GROUNDS {
            let behind = scene(what, wide(3), 1.5);
            for dark in [Some(true), Some(false), None] {
                for at in 0..3 {
                    let s = strip(&["Terminal", "Finder", "System Settings"], at, wide(3), &behind, 1.5, like(dark));
                    let (worst, usual) = readable(&s);
                    println!("{what}, theme {dark:?}, {at}: glass {} {:.2}, worst {worst:.2}, usual {usual:.2}", if s.pane.dark() { "dark" } else { "light" }, s.pane.tint.alpha);
                    assert!(worst >= 4.5, "{what} {dark:?} {at}: {worst}");
                }
            }
        }
    }

    /// The glass as it was (soft, 27 css px) beside the one it is now, for a full row: the new one may not be slower.
    #[test]
    fn how_long_the_glass_takes() {
        let (w, sheet) = (wide(12), R::new(30., 16., 1627., 173.));
        let shot = scene("colours", w, 0.75);
        let map = R::new(-48., -48., w + 96., 329.);
        let best = |f: &dyn Fn()| (0..if cfg!(debug_assertions) { 3 } else { 15 }).map(|_| { let t = Instant::now(); f(); t.elapsed().as_secs_f64() * 1000. }).fold(f64::MAX, f64::min);
        let was = best(&|| { glass::pane_at(Ground::from_image(&shot, map).as_ref(), sheet, 54., 1.5, &glass::Sort::default(), &like(Some(true))); });
        let now = best(&|| { glaze(Ground::soft_image(&shot, map, SOFT).as_ref(), sheet, 1.5, &like(Some(true))); });
        println!("the glass of 1627 x 173 at 1.5: {was:.1} ms with the old blur, {now:.1} ms now");
        assert!(now < was * 1.5, "{now} instead of {was}"); // other programs run here too
    }

    /// SMALL: a folder for the pictures; `strip-<ground>-<theme>-<apps>.png`.
    #[test]
    #[ignore = "writes pictures"]
    fn over_everything() {
        let dir = std::env::var("SMALL").expect("SMALL");
        for what in GROUNDS { for (theme, dark) in [("light", Some(false)), ("dark", Some(true))] { for n in [3, 8, 24] {
            // That of the Mac: twice as large as its picture.
            let k = if what == "mac" { 20. / 11. } else { 1.5 };
            let behind = scene(what, wide(n), k);
            let wish = Wish { amount: if what == "mac" { 0.5 } else { 0.55 }, ..like(dark) };
            let s = strip(&MANY[..n], if n == 24 { 9 } else { 1 }, wide(n), &behind, k, wish);
            let i = render(s.wide, 233., k, |c| s.draw(c));
            let from = (48. * k).round() as u32;
            let file = format!("{dir}/strip-{what}-{theme}-{n}.png");
            behind.cut(from, from, i.w(), i.h()).save_png(&file).unwrap();
            over(&file, &i, &file);
        } } }
    }

    /// SMALL: the folder with switcher.json and the pictures of shots.mjs in out/switcher. See NOTES.md of "small".
    #[test]
    #[ignore = "writes pictures"]
    fn beside_the_page() {
        const NAMES: [&str; 30] = ["Revit", "Chrome", "Finder", "Word", "Spotify", "Terminal", "Mail", "Calendar", "Notes", "Photos", "Figma", "Slack", "Excel", "Music", "Maps", "Zoom", "Paint", "Clock", "Weather", "Blender", "AutoCAD", "SketchUp", "Discord", "Teams", "Store", "Xbox", "Tips", "Camera", "Edge", "OneNote"];
        let dir = std::env::var("SMALL").expect("SMALL");
        let out = format!("{dir}/out/switcher");
        for c in Case::all(&dir, "switcher") {
            let (n, at) = (c.get("n").unwrap().parse::<usize>().unwrap(), c.get("at").unwrap().parse::<usize>().unwrap());
            let mut apps: Vec<One> = NAMES[..n].iter().map(|n| One { name: n.to_string(), target: if c.has("letters") { String::new() } else { n.to_string() } }).collect();
            if c.has("long") { apps[at].name = "Visual Studio Code Insiders".into(); }
            let much = ((c.w - 60.) / (n as f32 * 134. - 6. + 48.)).clamp(40. / 128., 1.);
            let whole = |v: f32| (v * much * c.scale + 1e-4).floor() / c.scale;
            let mut row = Row { open: true, at, apps, icon: whole(128.), gap: whole(6.), side: whole(24.), over: whole(23.) };
            let ground = std::fs::read(format!("{out}/{}-glass.png", c.name)).ok().and_then(|b| Image::decode(&b)).filter(|_| c.wish.skin != crate::settings::Skin::Solid).and_then(|i| Ground::soft_image(&i, R::new(-48., -48., c.w + 96., c.h + 96.), SOFT));
            let mut s = Strip { wide: c.w, scale: c.scale, forced: c.forced, wish: c.wish, ground, ..Strip::new() };
            let t = Instant::now();
            s.told(row.clone());
            let told = t.elapsed();
            let px = (row.icon * c.scale).round() as u32;
            if let Some(all) = std::fs::read(format!("{out}/{}-icons.png", c.name)).ok().and_then(|b| Image::decode(&b)) {
                // After quitting two there are fewer pictures than names: the first ones.
                for i in 0..all.w() / px { s.icons.insert(NAMES[i as usize].into(), Pic::There(all.cut(i * px, 0, px, px))); }
            }
            if c.name == "narrower" { for _ in 0..2 { row.apps.pop(); row.at = row.apps.len() - 1; s.told(row.clone()); } }
            let t = Instant::now();
            let i = render(c.w, c.h, c.scale, |p| s.draw(p));
            println!("{}: glass {:.1} ms, drawn {:.1} ms", c.name, told.as_secs_f64() * 1000., t.elapsed().as_secs_f64() * 1000.);
            over(&format!("{out}/{}-bare.png", c.name), &i, &format!("{out}/{}-ours.png", c.name));
        }
    }
}
