//! The sheets of ours in the place of a menu: Go to Folder and Connect to Server (a field for a path), the list of our keys, About, and the volume of
//! the app in front. From `whereTo` and `shortcuts` in ui/panel/menus.js and `about` and `sound` in app.js, with kit.css and panel/menus.css.
use super::{field::{self, Field}, lists::{self, Card}, orders, words};
use crate::{menus, native::{hud::{self, asked::{self, Forced}, glass::{self, Ground, Pane, Sort, Wish}}, pics}, sound, state::{lock, AppState}, windows_ui::px};
use tauri::{async_runtime::block_on, AppHandle, Manager};
use vt_draw::{now, render, Align, Canvas, Colour, Cursor, Face, Font, Image, Input, Look2, Name, Role, Sheet, R, number_of, Act};
use vt_win::Rect;
use windows::Win32::UI::WindowsAndMessaging::{WA_INACTIVE, WM_ACTIVATE, WM_CLOSE};

/// How it ends: gone, to the menu beside it, back to its menu; or a sentence for the bar while it stays.
#[derive(Clone, Debug, PartialEq)]
pub enum End { Gone, Turn(i32), Back, Sorry(String),
    /// Gone, and this opens: a page of Windows, and what to say when it does not.
    Launch(&'static str, &'static str),
}
pub enum Msg {
    /// At once: another one takes its place.
    Go,
    Blink(u32),
    /// The folder was opened, or a sentence that says why not.
    Went(Result<(), String>),
    Send,
}

/// Around the sheet, for its shadow: at the sides, above, under. As popup.css.
pub(super) const ROOM: (f32, f32, f32) = (30., 6., 44.);
/// How far around it the glass looks.
pub(super) const LOOK: f64 = 48.;
/// The most that it grows when a sentence comes.
const MORE: f32 = 56.;
pub(super) const FADE: f64 = 110.;
/// Between two values of the slider that are sent.
const STEP: f64 = 60.;
/// Buttons and fields do not take over the letter-spacing of the page.
const BUTTON: Font = Font::new(13., 500).em(0.);
const MAIN: Font = Font::new(13., 600).em(0.);
const TYPED: Font = Font::new(13., 400).em(0.);
const HEAD: Font = Font::new(13., 700);
pub(super) const SMALL: Font = Font::new(11., 400).line(14.);
const OOPS: Font = Font::new(12., 400).line(16.);
const NONE: Font = Font::new(13., 400).em(-0.02).line(16.);

/// What stands on it. Everything but the slow part is known before the glass is made.
#[derive(Clone, Debug, Default)]
pub struct Facts { pub name: String, pub path: String, pub target: String, pub count: usize, pub keys: Vec<(&'static str, &'static str)>, pub waits: bool }
/// long: the lines of the path.
pub struct Ask { pub card: Card, pub turn: u32, facts: Facts, w: f32, h: f32, long: Vec<String>, scale: f32 }
pub struct Laid { pub turn: u32, ask: Ask, ground: Option<Ground>, pane: Pane, wish: Wish, at: R, window: Rect, lit: Colour, tint: Colour, icon: Option<Image>, level: Option<(String, u8, bool)> }

impl Card {
    /// A sheet that stands for a menu has the small corners and the calm glass of one.
    fn is_menu(self) -> bool { matches!(self, Card::Keys | Card::Volume) }
    fn radius(self) -> f32 { if self.is_menu() { 12. } else { 28. } }
    fn sort(self) -> Sort { Sort { cover: if self.is_menu() { 0.12 } else { 0. }, ..Sort::default() } }
    fn is_field(self) -> bool { matches!(self, Card::Folder | Card::Server) }
    /// Title, button, and what the empty field says.
    fn words(self) -> [&'static str; 3] { if self == Card::Server { ["Connect to Server", "Connect", "\\\\server\\folder"] } else { ["Go to Folder", "Go", "C:\\Projects or ~\\Pictures"] } }
    fn sorry(self) -> &'static str { if self == Card::Server { "That server did not answer." } else { "That folder could not be opened." } }
}

impl Ask {
    /// On the thread of the bar: how large it is. `name`, `path`, `target`: of the app in front.
    pub fn new(app: &AppHandle, card: Card, turn: u32, name: String, path: String, target: String, scale: f32) -> Ask {
        let (on, waits) = { let st = app.state::<AppState>(); let s = lock(&st.settings); (lists::Keys { win_key: s.win_key, space: s.space_preview, shots: s.screenshots, force: false, switcher: s.switcher, mission: s.mission }, !s.welcomed) };
        let keys = if card == Card::Keys { lists::shortcuts(lists::Keys { force: orders::key_is_ours(), ..on }) } else { vec![] };
        Ask::of(card, turn, Facts { name, path, target, count: 0, keys, waits }, scale)
    }
    pub fn of(card: Card, turn: u32, facts: Facts, scale: f32) -> Ask {
        let mut long = vec![];
        let (w, h) = match card {
            Card::Folder | Card::Server => (300., 135.),
            Card::Volume => (230., 56.),
            Card::About => {
                render(1., 1., scale, |c| long = c.broken(&facts.path, &SMALL, 220., 8).into_iter().map(|l| l.0).collect());
                (260., 160. + if long.is_empty() { 0. } else { 4. + 14. * long.len() as f32 })
            }
            Card::Keys => (280., 45. + 24. * facts.keys.len() as f32 + if facts.waits { 60. } else { 0. }),
        };
        Ask { card, turn, facts, w, h, long, scale }
    }
}
/// The glass and what takes time. From a worker thread. `corner`: the upper left corner of the sheet, pixels of the screen.
pub fn lay(app: &AppHandle, mut ask: Ask, corner: (i32, i32)) -> Option<Laid> {
    let (m, k) = *lock(&app.state::<AppState>().monitor);
    let p = |v: f32| px(v as f64, k);
    let (w, h, edge) = (p(ask.w), p(ask.h), px(5., k));
    let sheet = Rect { x: corner.0.min(m.x + m.w - w - edge).max(m.x + edge), y: corner.1, w, h };
    let window = Rect { x: sheet.x - p(ROOM.0), y: sheet.y - p(ROOM.1), w: w + 2 * p(ROOM.0), h: h + p(ROOM.1) + p(ROOM.2) };
    let more = px(LOOK, k);
    let (x, y) = ((sheet.x - more).max(m.x), (sheet.y - more).max(m.y));
    let around = Rect { x, y, w: (sheet.x + w + more).min(m.x + m.w) - x, h: (sheet.y + h + p(MORE) + more).min(m.y + m.h) - y };
    let wish = Wish::of(app);
    let (at, ground) = hud::ground(app, "a sheet of the menu bar", around, sheet, window, k, &wish);
    let pane = glass::pane(ground.as_ref(), at.w, at.h, ask.card.radius(), k as f32, &ask.card.sort(), &wish);
    let mut icon = None;
    let mut level = None;
    if matches!(ask.card, Card::About | Card::Volume) {
        let (now, _) = orders::now(app, lists::View::App);
        ask.facts.count = now.count();
        if ask.card == Card::Volume { level = Some(orders::level(now.front.as_ref())?); } else {
            let of = [&ask.facts.target, &ask.facts.path].into_iter().find(|s| !s.is_empty()).map_or("C:\\Windows\\explorer.exe", |s| s.as_str());
            icon = pics::icon(app, of, p(64.) as u32).and_then(|b| Image::decode(&b));
        }
    }
    let [r, g, b] = glass::accent(app);
    Some(Laid { turn: ask.turn, ask, ground, pane, wish, at, window, lit: glass::lit(app), tint: Colour::rgb(r, g, b), icon, level })
}

/// The things that can be pressed or have the keys.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Spot { Field, Cancel, Main, Back, Slider, Mute }

/// What the window needs of its sheet, so that a test can do without one.
pub struct Slip {
    l: Laid, app: Option<AppHandle>, end: Box<dyn Fn(End) + Send>, forced: Option<Forced>,
    field: Field, scroll: f32, blink: u32, caret: bool, busy: bool, oops: Option<String>,
    focus: Option<Spot>, keys: bool, over: Option<Spot>, pressed: Option<Spot>,
    sent: f64, unsent: bool, fading: Option<f64>,
}

/// On the thread of the bar.
pub fn open<M: Send + 'static>(near: &Sheet<M>, app: AppHandle, l: Laid, end: impl Fn(End) + Send + 'static) -> Result<Sheet<Msg>, String> {
    let window = l.window;
    let look = Look2 { title: if l.ask.card.is_field() { l.ask.card.words()[0] } else { "Mac_into_pc" }, topmost: true, through: false, focusable: true, class: "MacIntoPcSlip" };
    let s = near.beside(look, move |s: &Sheet<Msg>| { let mut x = Slip::new(l, Some(app), Box::new(end)); x.awake(s); x })?;
    s.place(window.x, window.y, window.w, window.h);
    s.show(true);
    keys(s.hwnd() as i64);
    Ok(s)
}
/// It gets the keys once it is on the screen.
pub(super) fn keys(h: i64) {
    crate::background::aside(move || {
        use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::IsWindowVisible};
        for _ in 0..40 { if unsafe { IsWindowVisible(HWND(h as _)) }.as_bool() { break; } std::thread::sleep(std::time::Duration::from_millis(10)); }
        if !vt_win::focus_window(h) { crate::state::log("a sheet of the menu bar has no keyboard"); }
    });
}

/// The colours of the page for this glass (tokens.css, kit.css).
pub(super) struct Dress { pub ink: Colour, pub quiet: Colour, end: Colour, fill: Colour, pub hover: Colour, press: Colour, pub track: Colour, stroke: Colour, pub rule: Colour, danger: Colour, on_danger: Colour, pub dark: bool }
pub(super) fn dress(pane: &Pane, forced: Option<Forced>) -> Dress {
    let (dark, k, w) = (pane.dark(), Colour::BLACK, Colour::WHITE);
    if let Some(f) = forced {
        return Dress { ink: f.text, quiet: f.text, end: f.text, fill: f.canvas, hover: f.canvas, press: f.canvas, track: f.text.a(0.4), stroke: f.border, rule: f.border, danger: f.text, on_danger: f.canvas, dark };
    }
    let ink = pane.ink();
    if dark { return Dress { ink, quiet: ink.a(0.82), end: ink.a(0.901), fill: w.a(0.11), hover: w.a(0.18), press: w.a(0.27), track: w.a(0.22), stroke: w.a(0.14), rule: ink.a(0.13), danger: Colour::hex(0xff8f8a), on_danger: Colour::hex(0x2a0a09), dark }; }
    // On white, white wells cannot be seen.
    let white = pane.glass.is_none() || pane.tint.white;
    let (fill, hover, press, track) = if white { (k.a(0.05), k.a(0.09), k.a(0.15), k.a(0.11)) } else { (w.a(0.4), w.a(0.62), w.a(0.8), k.a(0.13)) };
    Dress { ink, quiet: ink.a(0.78), end: ink.a(0.879), fill, hover, press, track, stroke: k.a(0.1), rule: ink.a(0.13), danger: Colour::hex(0xb3261e), on_danger: w, dark }
}
impl Slip {
    fn new(l: Laid, app: Option<AppHandle>, end: Box<dyn Fn(End) + Send>) -> Slip {
        let focus = match l.ask.card { c if c.is_field() => Some(Spot::Field), Card::Volume => Some(Spot::Slider), _ => None };
        let forced = if app.is_some() { Forced::now() } else { None };
        Slip { l, app, end, forced, field: Field::default(), scroll: 0., blink: 0, caret: true, busy: false, oops: None, focus, keys: false, over: None, pressed: None, sent: f64::MIN, unsent: false, fading: None }
    }
    fn card(&self) -> Card { self.l.ask.card }
    fn dress(&self) -> Dress { dress(&self.l.pane, self.forced) }

    // ---------- where things are: css px from the corner of the sheet ----------
    fn place(&self, s: Spot) -> R {
        let low = self.l.ask.h - 44.;
        match s {
            Spot::Field => R::new(16., 48., 268., 28.),
            Spot::Cancel => R::new(16., low, 130., 28.), Spot::Main => R::new(154., low, 130., 28.),
            Spot::Back => R::new(5., 5., self.l.ask.w - 10., 24.),
            Spot::Slider => R::new(15., 23., self.l.ask.w - 62., 24.), Spot::Mute => R::new(self.l.ask.w - 39., 23., 24., 24.),
        }
    }
    fn spots(&self) -> &'static [Spot] { match self.card() { Card::Folder | Card::Server => &[Spot::Field, Spot::Cancel, Spot::Main], Card::Keys => &[Spot::Back], Card::Volume => &[Spot::Slider, Spot::Mute], Card::About => &[] } }
    fn at(&self, x: f32, y: f32) -> Option<Spot> { let (x, y) = (x - self.l.at.x, y - self.l.at.y); self.spots().iter().copied().find(|s| self.place(*s).has(x, y)) }
    fn track(&self) -> R { let r = self.place(Spot::Slider); R::new(r.x + 22., r.y + 10., r.w - 22., 4.) }

    // ---------- drawing ----------
    fn draw(&self, c: &mut Canvas) {
        let (l, d) = (&self.l, self.dress());
        glass::lay(c, l.at, self.card().radius(), &l.pane);
        c.save();
        c.translate(l.at.x, l.at.y);
        c.crisp(true);
        if let Some(f) = self.forced { let r = R::new(0., 0., l.at.w, l.at.h); c.fill(r, self.card().radius(), f.canvas); c.stroke(r, self.card().radius(), 1., f.border); }
        match self.card() { Card::Folder | Card::Server => self.draw_field(c, &d), Card::Keys => self.draw_keys(c, &d), Card::About => self.draw_about(c, &d), Card::Volume => self.draw_volume(c, &d) }
        c.restore();
    }
    /// `:focus-visible`: only when the keys were used last.
    fn ring(&self, c: &mut Canvas, s: Spot, radius: f32) { if self.keys && self.focus == Some(s) { c.stroke_out(self.place(s).inset(-1.), radius + 1., 3., self.l.tint.a(0.6)); } }
    fn draw_field(&self, c: &mut Canvas, d: &Dress) {
        let [title, go, hint] = self.card().words();
        c.text(title, &HEAD, R::new(22., 22., 256., 16.), d.ink, Align::Left);
        let r = self.place(Spot::Field);
        c.fill(r, 14., d.fill);
        c.stroke(r, 14., 0.5, d.stroke);
        if self.focus == Some(Spot::Field) { c.stroke_out(r, 14., 3., self.l.tint.a(0.6)); }
        let inner = R::new(r.x + 12., r.y, r.w - 24., r.h);
        if self.field.is_empty() { c.text(hint, &TYPED, inner, d.quiet, Align::Left); }
        c.save();
        c.clip(R { x: inner.x - 1., w: inner.w + 2., ..inner }, 0.);
        let x = |c: &Canvas, n: usize| inner.x - self.scroll + c.measure(&self.field.head(n), &TYPED);
        let (a, b) = self.field.chosen();
        if a < b { let (l, r) = (x(c, a), x(c, b)); c.fill(R::new(l, inner.y + 6., r - l, 16.), 0., self.l.tint.a(0.55)); }
        c.text(&self.field.text(), &TYPED, R::new(inner.x - self.scroll, inner.y, 20_000., inner.h), d.ink, Align::Left);
        if a == b && self.caret && self.focus == Some(Spot::Field) { let l = x(c, a); c.fill(R::new(l, inner.y + 6., 1., 16.), 0., d.ink); }
        c.restore();
        if let Some(text) = &self.oops {
            // As high as the sheet has grown for it.
            let high = self.l.ask.h - 135. - 10.;
            c.fill(R::new(16., 86., 268., high), 12., d.hover);
            c.fill(R::new(26., 93., 16., 16.), 8., d.danger);
            c.text("!", &Font::new(11., 700), R::new(26., 93., 16., 16.), d.on_danger, Align::Centre);
            c.lines(text, &OOPS, R::new(50., 93., 222., high - 14.), d.ink, Align::Left, 2);
        }
        for (s, words, font) in [(Spot::Cancel, "Cancel", &BUTTON), (Spot::Main, go, &MAIN)] {
            let (r, on) = (self.place(s), self.over == Some(s));
            let main = s == Spot::Main && self.forced.is_none();
            c.fill(r, 14., if main { self.l.lit } else if on { d.press } else { d.hover });
            if self.pressed == Some(s) && on { c.fill(r, 14., Colour::BLACK.a(0.08)); }
            if self.forced.is_some() { c.stroke(r, 14., 1., d.stroke); }
            c.text(words, font, r, if main { Colour::WHITE } else { d.ink }, Align::Centre);
            self.ring(c, s, 14.);
        }
    }
    fn draw_keys(&self, c: &mut Canvas, d: &Dress) {
        let font = Font::new(13., if d.dark { 400 } else { 500 }).em(-0.02);
        let r = self.place(Spot::Back);
        let lit = self.over == Some(Spot::Back) || self.focus == Some(Spot::Back);
        if lit { c.fill(r, 7., self.l.lit); }
        let ink = if lit { Colour::WHITE } else { d.ink };
        c.symbol("back", 14., r.x + 20., r.y + 12., ink);
        c.text("Help", &font, R::new(r.x + 36.5, r.y + 4., 200., 16.), ink, Align::Left);
        c.fill(R::new(16., 34., self.l.ask.w - 32., 1.), 0., d.rule);
        for (i, (what, keys)) in self.l.ask.facts.keys.iter().enumerate() {
            let y = 44. + 24. * i as f32;
            c.text(what, &font, R::new(16., y, 200., 16.), d.ink, Align::Left);
            c.text(keys, &font, R::new(16., y, self.l.ask.w - 34., 16.), d.end, Align::Right);
        }
        if self.l.ask.facts.waits { c.lines("Most of these keys work after Start in the welcome window.", &NONE, R::new(15., 54. + 24. * self.l.ask.facts.keys.len() as f32, self.l.ask.w - 30., 32.), d.quiet, Align::Left, 2); }
    }
    fn draw_about(&self, c: &mut Canvas, d: &Dress) {
        let (f, w) = (&self.l.ask.facts, self.l.ask.w);
        if let Some(i) = &self.l.icon { let k = 64. / i.w().max(i.h()).max(1) as f32; let (iw, ih) = (i.w() as f32 * k, i.h() as f32 * k); c.image(i, R::new((w - iw) / 2., 24. + (64. - ih) / 2., iw, ih), 1.); }
        c.text(&f.name, &Font::new(15., 700), R::new(20., 100., w - 40., 20.), d.ink, Align::Centre);
        c.text(&if f.count == 1 { "1 window".into() } else { format!("{} windows", f.count) }, &SMALL, R::new(20., 124., w - 40., 14.), d.quiet, Align::Centre);
        for (i, l) in self.l.ask.long.iter().enumerate() { c.text(l, &SMALL, R::new(20., 142. + 14. * i as f32, w - 40., 14.), d.quiet, Align::Centre); }
    }
    fn draw_volume(&self, c: &mut Canvas, d: &Dress) {
        let Some((_, level, muted)) = &self.l.level else { return };
        c.text("Volume", &Font::new(11., 600).em(-0.26 / 11.), R::new(15., 8., 120., 14.), d.quiet, Align::Left);
        let (r, t, m) = (self.place(Spot::Slider), self.track(), self.place(Spot::Mute));
        c.symbol(if *muted { "mute" } else { "volume" }, 14., r.x + 7., r.y + 12., d.ink);
        c.fill(t, 2., d.track);
        let part = t.w * *level as f32 / 100.;
        c.save();
        c.clip(R { w: part, ..t }, 0.);
        c.fill(t, 2., d.ink.a(if *muted { 0.45 } else { 1. }));
        c.restore();
        if self.over == Some(Spot::Slider) || self.pressed == Some(Spot::Slider) || (self.keys && self.focus == Some(Spot::Slider)) {
            let knob = R::new(t.x + part - 10., t.y - 5., 20., 14.);
            c.shadow(knob, 7., 4., 1., Colour::BLACK.a(0.35));
            c.fill(knob, 7., Colour::WHITE);
        }
        let on = self.over == Some(Spot::Mute);
        c.fill(m, 12., if *muted { if d.dark { Colour::WHITE } else { self.l.lit } } else if on { d.press } else { d.hover });
        c.symbol("mute", 13., m.x + 12., m.y + 12., if !*muted { d.ink } else if d.dark { self.l.lit } else { Colour::WHITE });
        self.ring(c, Spot::Mute, 12.);
    }

    // ---------- what happens ----------
    fn awake(&mut self, s: &Sheet<Msg>) { self.caret = true; self.blink += 1; if self.card().is_field() { s.after(530., Msg::Blink(self.blink)); } }
    fn leave(&mut self, e: End, s: &Sheet<Msg>) {
        if self.fading.is_some() { return; }
        self.flush(true, s);
        (self.end)(e);
        self.fading = Some(now());
        s.after(if asked::still() { 0. } else { FADE }, Msg::Go);
        s.redraw();
    }
    /// The caret stays in sight.
    fn follow(&mut self, s: &Sheet<Msg>) {
        let (mut x, mut all) = (0., 0.);
        render(1., 1., self.l.ask.scale, |c| { x = c.measure(&self.field.head(self.field.caret()), &TYPED); all = c.measure(&self.field.text(), &TYPED); });
        let wide = self.place(Spot::Field).w - 24.;
        self.scroll = self.scroll.min(x).max(x - wide + 1.).min((all - wide + 1.).max(0.)).max(0.);
        self.awake(s);
        s.redraw();
    }
    /// Which letter lies there.
    fn letter(&self, x: f32) -> usize {
        let x = x - self.l.at.x - self.place(Spot::Field).x - 12. + self.scroll;
        let (mut best, mut near) = (0, f32::MAX);
        render(1., 1., self.l.ask.scale, |c| for n in 0..=self.field.len() { let d = (c.measure(&self.field.head(n), &TYPED) - x).abs(); if d < near { (best, near) = (n, d); } else { break; } });
        best
    }
    fn go(&mut self, s: &Sheet<Msg>) {
        let (text, Some(app)) = (self.field.text(), self.app.clone()) else { return };
        if self.busy || text.trim().is_empty() { return; }
        let (me, sorry) = (s.clone(), self.card().sorry());
        self.busy = crate::background::aside(move || { let done = crate::background::guard(|| menus::order(&app, &format!("to:{text}"))).unwrap_or_else(|| Err(String::new())); me.send(Msg::Went(done.map_err(|e| words::why(&e, sorry)))); });
    }
    /// A sentence under the field: the sheet grows, over the same picture.
    fn say(&mut self, text: String) {
        let mut n = 0;
        render(1., 1., self.l.ask.scale, |c| n = c.broken(&text, &OOPS, 222., 2).len());
        self.oops = Some(text);
        let (h, k) = (135. + 24. + 16. * n as f32, self.l.ask.scale);
        if h == self.l.ask.h { return; }
        self.l.ask.h = h;
        self.l.at.h = (h * k).round() / k;
        self.l.pane = glass::pane(self.l.ground.as_ref(), self.l.at.w, self.l.at.h, self.card().radius(), k, &self.card().sort(), &self.l.wish);
        self.l.window.h = ((h + ROOM.1 + ROOM.2) * k).round() as i32;
    }
    fn act(&mut self, p: Spot, s: &Sheet<Msg>) {
        match p {
            Spot::Cancel | Spot::Back => self.leave(End::Back, s),
            Spot::Main => self.go(s),
            Spot::Mute => if let Some((id, _, muted)) = &mut self.l.level {
                *muted = !*muted;
                let (id, on) = (id.clone(), *muted);
                sound_of(id, None, Some(on), s);
                s.redraw();
            },
            _ => {}
        }
    }
    /// The slider: at most every 60 ms, and once more at the end.
    fn level(&mut self, v: f32, s: &Sheet<Msg>) {
        let v = v.round().clamp(0., 100.) as u8;
        let Some((_, level, _)) = &mut self.l.level else { return };
        if *level == v { return; }
        *level = v;
        s.redraw();
        if !std::mem::replace(&mut self.unsent, true) { let wait = STEP - (now() - self.sent); if wait <= 0. { self.flush(false, s); } else { s.after(wait, Msg::Send); } }
    }
    fn flush(&mut self, last: bool, s: &Sheet<Msg>) {
        if !self.unsent && !(last && self.pressed == Some(Spot::Slider)) { return; }
        (self.unsent, self.sent) = (false, now());
        if let Some((id, v, _)) = &self.l.level { sound_of(id.clone(), Some(*v), None, s); }
    }
    fn pull(&mut self, x: f32, s: &Sheet<Msg>) { let t = self.track(); self.level((x - self.l.at.x - t.x) / t.w * 100., s); }

    fn key(&mut self, vk: u16, ctrl: bool, shift: bool, s: &Sheet<Msg>) {
        const ENTER: u16 = 13;
        if vk == 27 { return self.leave(End::Gone, s); }
        if vk == 9 {
            let all = self.spots();
            if all.is_empty() { return; }
            let i = self.focus.and_then(|f| all.iter().position(|s| *s == f));
            self.focus = Some(all[match (i, shift) { (None, _) => 0, (Some(i), false) => (i + 1) % all.len(), (Some(i), true) => (i + all.len() - 1) % all.len() }]);
            self.keys = true;
            self.awake(s);
            return s.redraw();
        }
        match (self.focus, vk) {
            (Some(Spot::Field), ENTER) => self.go(s),
            (Some(Spot::Field), _) => if self.field.key(vk, ctrl, shift, &mut field::Board(s.hwnd())) { self.follow(s); },
            (Some(Spot::Slider), 0x21..=0x28) => {
                let v = self.l.level.as_ref().map_or(0, |l| l.1) as f32;
                self.keys = true;
                self.level(match vk { 0x26 | 0x27 => v + 2., 0x25 | 0x28 => v - 2., 0x21 => v + 10., 0x22 => v - 10., 0x24 => 0., _ => 100. }, s);
            }
            (Some(p), ENTER | 32) => self.act(p, s),
            // Left and right go to the menu beside this one.
            (_, 0x25) => self.leave(End::Turn(-1), s),
            (_, 0x27) => self.leave(End::Turn(1), s),
            (_, 0x26 | 0x28) if self.card() == Card::Keys => { self.focus = Some(Spot::Back); s.redraw(); }
            _ => {}
        }
    }
}
fn sound_of(id: String, level: Option<u8>, muted: Option<bool>, s: &Sheet<Msg>) {
    let me = s.clone();
    crate::background::aside(move || if let Err(e) = block_on(sound::sound_set_app(id, level.map(f64::from), muted)) { me.send(Msg::Went(Err(words::why(&e, "The volume of this app did not change.")))); });
}

impl Slip {
    /// Whose sheet it is.
    fn number(p: Spot) -> u64 { number_of(format!("{p:?}")) }
}
impl Face for Slip {
    type Msg = Msg;
    fn names(&self) -> Vec<Name> {
        let (f, card, at) = (&self.l.ask.facts, self.card(), self.l.at);
        let (title, app) = (card.words(), &f.name);
        let mut out = vec![match card {
            Card::Folder | Card::Server => Name::window(Role::Group, title[0]), Card::Keys => Name::window(Role::Menu, "Keyboard Shortcuts of Mac_into_pc"),
            Card::About => Name::window(Role::Group, format!("About {app}")), Card::Volume => Name::window(Role::Group, format!("Volume of {app}")),
        }];
        if self.fading.is_some() { return out; }
        let n = |p: Spot, role, text: String| Name::new(Slip::number(p), role, self.place(p).moved(at.x, at.y), text).here(self.focus == Some(p));
        let line = |y: f32, text: String| Name::new(number_of(("line", y as i32)), Role::Text, R::new(at.x + 16., at.y + y, at.w - 32., 16.), text);
        match card {
            Card::Folder | Card::Server => {
                out.push(n(Spot::Field, Role::Field, title[0].into()).value(self.field.text()).help(title[2]));
                out.extend(self.oops.iter().map(|t| line(93., t.clone())));
                out.extend([n(Spot::Cancel, Role::Button, "Cancel".into()), n(Spot::Main, Role::Button, title[1].into())]);
            }
            Card::Keys => {
                out.push(n(Spot::Back, Role::Line, "Help".into()));
                out.extend(f.keys.iter().enumerate().map(|(i, (what, keys))| line(44. + 24. * i as f32, format!("{what}, {keys}"))));
                if f.waits { out.push(line(54. + 24. * f.keys.len() as f32, "Most of these keys work after Start in the welcome window.".into())); }
            }
            Card::About => {
                out.extend([line(100., app.clone()), line(124., if f.count == 1 { "1 window".into() } else { format!("{} windows", f.count) })]);
                if !f.path.is_empty() { out.push(line(142., f.path.clone())); }
            }
            Card::Volume => if let Some((_, level, muted)) = &self.l.level {
                out.push(n(Spot::Slider, Role::Slider, format!("Volume of {app}")).at(f32::from(*level) / 100., format!("{level}%")));
                out.push(n(Spot::Mute, Role::Button, format!("Mute {app}")).on(*muted));
            },
        }
        out
    }
    fn act(&mut self, id: u64, a: Act, s: &Sheet<Msg>) -> bool {
        let Act::Set(k) = a else { return false };
        if id == Slip::number(Spot::Slider) && self.fading.is_none() { self.level(k * 100., s); }
        true
    }
    fn paint(&mut self, c: &mut Canvas, t: f64) -> bool {
        if let Some(from) = self.fading { c.opacity((1. - (t - from) / FADE).clamp(0., 1.) as f32); }
        self.draw(c);
        self.fading.is_some_and(|from| t - from < FADE)
    }
    fn input(&mut self, i: Input, s: &Sheet<Msg>) {
        if self.fading.is_some() { return; }
        match i {
            Input::Move { x, y } => {
                match self.pressed { Some(Spot::Field) => { let n = self.letter(x); self.field.go(n, true); self.follow(s); } Some(Spot::Slider) => self.pull(x, s), _ => {} }
                let over = self.at(x, y);
                if over != self.over { self.over = over; s.cursor(if over == Some(Spot::Field) { Cursor::Text } else { Cursor::Arrow }); s.redraw(); }
            }
            Input::Leave => if self.over.take().is_some() { s.redraw(); },
            Input::Down { x, y, button: 0, double, shift, .. } => {
                let Some(p) = self.at(x, y) else {
                    // Beside the sheet, in its shadow: a click there closes it, as everywhere else.
                    if !self.l.at.has(x, y) { self.leave(End::Gone, s); }
                    return;
                };
                (self.pressed, self.focus, self.keys) = (Some(p), Some(p), false);
                match p { Spot::Field => { let n = self.letter(x); if double { self.field.word_at(n); self.pressed = None; } else { self.field.go(n, shift); } self.follow(s); } Spot::Slider => self.pull(x, s), _ => {} }
                s.redraw();
            }
            Input::Up { x, y, button: 0 } => {
                if self.pressed == Some(Spot::Slider) { self.flush(true, s); }
                if let Some(p) = self.pressed.take().filter(|p| self.at(x, y) == Some(*p)) { self.act(p, s); }
                s.redraw();
            }
            Input::Wheel { by, x, y } if self.at(x, y) == Some(Spot::Slider) => { let v = self.l.level.as_ref().map_or(0, |l| l.1) as f32; self.level(v - by.signum() * 2., s); }
            Input::Key { vk, ctrl, shift, alt: false } => self.key(vk, ctrl, shift, s),
            Input::Text(t) if self.focus == Some(Spot::Field) && !t.is_control() => { self.field.put(&t.to_string()); self.follow(s); }
            Input::Lost => { self.pressed = None; s.redraw(); }
            _ => {}
        }
    }
    fn told(&mut self, m: Msg, s: &Sheet<Msg>) {
        match m {
            Msg::Go => { self.flush(true, s); self.fading = Some(f64::MIN); s.close(); }
            Msg::Blink(n) => if n == self.blink && self.fading.is_none() {
                self.caret = !self.caret;
                s.after(530., Msg::Blink(n));
                if self.focus == Some(Spot::Field) { s.redraw_part(self.place(Spot::Field).moved(self.l.at.x, self.l.at.y)); }
            },
            Msg::Went(Ok(())) => { self.busy = false; self.leave(End::Gone, s); }
            Msg::Went(Err(e)) if self.card().is_field() => {
                self.busy = false;
                self.say(e);
                let w = self.l.window;
                s.place(w.x, w.y, w.w, w.h);
                s.redraw();
            }
            Msg::Went(Err(e)) => (self.end)(End::Sorry(e)),
            Msg::Send => if self.unsent { self.flush(false, s); },
        }
    }
    fn message(&mut self, m: u32, w: usize, _: isize, s: &Sheet<Msg>) -> Option<isize> {
        // Another window has the keys now. Alt+F4.
        if (m == WM_ACTIVATE && w as u32 & 0xffff == WA_INACTIVE) || m == WM_CLOSE { self.leave(End::Gone, s); }
        None
    }
}

#[cfg(test)]
#[path = "slip_tests.rs"]
mod tests;
