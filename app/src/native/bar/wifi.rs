//! The sheet under the Wi-Fi sign: the switch, whether a cable is connected, the networks in reach, and the ways to the settings of Windows. A click on a network that Windows knows
//! connects with its saved profile; for any other one the list of Windows itself opens, where the password is typed: we never ask for one.
//! All calls to the Wi-Fi service are on the thread of `network::Watch`, which is there only as long as this sheet.
use super::slip::{self, dress, Dress, End, FADE, LOOK, ROOM, SMALL};
use crate::{native::hud::{self, asked::{self, Forced}, glass::{self, Ground, Pane, Sort, Wish}, spoken}, state::{lock, AppState}, windows_ui::px};
use tauri::{AppHandle, Manager};
use vt_draw::{now, number_of, Act, Align, Canvas, Colour, Face, Font, Input, Look2, Name, Role, Sheet, R};
use vt_system::network::{Around, Net, News, Reach, Watch};
use vt_win::Rect;
use windows::Win32::UI::WindowsAndMessaging::{WA_INACTIVE, WM_ACTIVATE, WM_CLOSE};

// Who tells of the networks. A test has an adapter of its own: the real one is never told anything there.
#[cfg(not(test))]
use real::{first, flip, follow};
#[cfg(test)]
use tests::{first, flip, follow};
#[cfg(not(test))]
mod real {
    use super::*;
    pub fn first() -> Around { vt_system::network::around(false) }
    pub fn follow(told: impl Fn(News) + Send + 'static) -> Option<Watch> { vt_system::network::watch(told) }
    pub fn flip(app: &AppHandle, on: bool) -> Result<(), String> { crate::commands::set_from(app, "menubar", "wifi", &on.into()) }
}

pub enum Msg {
    /// At once: another one takes its place.
    Go,
    News(News),
    /// The switch was used: it went, or why not. And: what it shows is no longer only a wish.
    Went(Result<(), String>), Late,
}

pub const WIDE: f32 = 300.;
const ROUND: f32 = 12.;
/// Around everything, the row of the switch, a hairline with its air, a small head, a network, a line of words.
const PAD: f32 = 5.;
const TOP: f32 = 30.;
const RULE: f32 = 11.;
const HEAD: f32 = 22.;
const ROW: f32 = 32.;
const LINE: f32 = 24.;
/// So many of the others are seen without the wheel.
const MOST: usize = 8;
/// The switch shows what was asked for so long, whatever the adapter still says.
const HOLD: f64 = 5000.;
/// The first list may take so long; after that the sheet opens without it.
const FIRST: std::time::Duration = std::time::Duration::from_millis(150);
const TITLE: Font = Font::new(13., 700).em(-0.02);
const GROUP: Font = Font::new(11., 600).em(-0.26 / 11.);
/// The calm glass of a menu.
fn sort() -> Sort { Sort { cover: 0.12, ..Sort::default() } }

const NO_HARDWARE: &str = "No Wi-Fi Hardware";
const STOPPED: &str = "The Wi-Fi Service Is Not Running";
const LOOKING: &str = "Looking for Networks\u{2026}";
const NOTHING: &str = "No Networks Found";
const REFUSED: &str = "Windows shows networks only when Location is on.";

/// What can be pressed. A network by the number of its name: the rows may change places between press and release.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Spot { Switch, Cable, Net(u64), Place, More }
/// What stands between the two hairlines. Cable: whether it is connected.
#[derive(Clone, Debug, PartialEq)]
enum Bit { Cable(bool), Head(&'static str), Net(usize), Grey(&'static str), Place }
/// bits: with their place from the upper edge of the list, which is `tall` as a whole and seen through `list`. css px from the corner of the sheet.
#[derive(Clone, Debug, Default, PartialEq)]
struct Plan { h: f32, list: R, tall: f32, bits: Vec<(Bit, f32, f32)>, more: R }
/// most: the sheet is never higher.
fn plan(a: &Around, on: bool, looking: bool, most: f32) -> Plan {
    // The connected one and those with a profile come first.
    let known = a.nets.iter().filter(|n| n.known || n.connected).count();
    let others = a.nets.len() - known;
    let mut all: Vec<(Bit, f32)> = a.ethernet.map(|c| (Bit::Cable(c), ROW)).into_iter().collect();
    match a.state {
        Reach::None => all.push((Bit::Grey(NO_HARDWARE), LINE)),
        Reach::Stopped => all.push((Bit::Grey(STOPPED), LINE)),
        _ if !on => {}
        Reach::Refused => all.extend([(Bit::Grey(REFUSED), LINE + 16.), (Bit::Place, LINE)]),
        _ if a.nets.is_empty() => all.push((Bit::Grey(if looking || a.state == Reach::Off { LOOKING } else { NOTHING }), LINE)),
        _ => {
            let rows = |r: std::ops::Range<usize>| r.map(|i| (Bit::Net(i), ROW));
            if known > 0 { all.push((Bit::Head(if known == 1 { "Known Network" } else { "Known Networks" }), HEAD)); }
            all.extend(rows(0..known));
            if others > 0 { all.push((Bit::Head("Other Networks"), HEAD)); }
            all.extend(rows(known..a.nets.len()));
        }
    }
    let mut tall = 0.;
    let bits: Vec<_> = all.into_iter().map(|(b, h)| { tall += h; (b, tall - h, h) }).collect();
    let (y, end) = (PAD + TOP + RULE, LINE + PAD);
    let seen = (tall - ROW * others.saturating_sub(MOST) as f32).min(most - y - RULE - end).max(0.);
    let more = y + if seen > 0. { seen + RULE } else { 0. };
    Plan { h: more + end, list: R::new(PAD, y, WIDE - 2. * PAD, seen), tall, bits, more: R::new(PAD, more, WIDE - 2. * PAD, LINE) }
}
fn is_on(a: &Around) -> bool { matches!(a.state, Reach::On | Reach::Refused) }

pub struct Laid { pub turn: u32, news: News, ground: Option<Ground>, pane: Pane, wish: Wish, at: R, window: Rect, lit: Colour, tint: Colour, scale: f32, most: f32 }
/// The glass and what takes time. From a worker thread. `corner`: the upper left corner of the sheet, pixels of the screen.
pub fn lay(app: &AppHandle, turn: u32, corner: (i32, i32)) -> Laid {
    // While the picture behind is taken, the list that Windows has already is read.
    let (tell, told) = std::sync::mpsc::channel();
    crate::background::aside(move || tell.send(first()));
    let (m, k) = *lock(&app.state::<AppState>().monitor);
    let p = |v: f32| px(v as f64, k);
    let most = (((m.y + m.h - corner.1) as f64 / k) as f32 - 20.).max(200.);
    // As high as it can become with one known network: a longer list looks a little past the picture, which then goes on as at its edge.
    let high = most.min(PAD + TOP + 2. * RULE + 2. * HEAD + ROW * (MOST + 4) as f32 + LINE + PAD);
    let (w, edge, more) = (p(WIDE), px(5., k), px(LOOK, k));
    let (x, y) = (corner.0.min(m.x + m.w - w - edge).max(m.x + edge), corner.1);
    let (left, top) = ((x - more).max(m.x), (y - more).max(m.y));
    let around = Rect { x: left, y: top, w: (x + w + more).min(m.x + m.w) - left, h: (y + p(high) + more).min(m.y + m.h) - top };
    let whole = |h: i32| (Rect { x, y, w, h }, Rect { x: x - p(ROOM.0), y: y - p(ROOM.1), w: w + 2 * p(ROOM.0), h: h + p(ROOM.1) + p(ROOM.2) });
    let (sheet, window) = whole(p(high));
    let wish = Wish::of(app);
    let (mut at, ground) = hud::ground(app, "a sheet of the menu bar", around, sheet, window, k, &wish);
    let news = News { around: told.recv_timeout(FIRST).unwrap_or(Around { state: Reach::On, ..Around::default() }), looking: true, joining: None };
    let h = p(plan(&news.around, is_on(&news.around), true, most).h);
    at.h = (h as f64 / k) as f32;
    let pane = glass::pane(ground.as_ref(), at.w, at.h, ROUND, k as f32, &sort(), &wish);
    let [r, g, b] = glass::accent(app);
    Laid { turn, news, ground, pane, wish, at, window: whole(h).1, lit: glass::lit(app), tint: Colour::rgb(r, g, b), scale: k as f32, most }
}

/// What a press leads to. Apart from doing it, so that a test can ask without a window.
#[derive(Clone, Debug, PartialEq)]
enum Do { Nothing, Join(String), Flip(bool), End(End) }

pub struct Air {
    l: Laid, app: Option<AppHandle>, end: Box<dyn Fn(End) + Send>, forced: Option<Forced>, watch: Option<Watch>,
    plan: Plan, scroll: f32,
    /// The one line that is marked, by the mouse or by the keys, as in a menu.
    hot: Option<Spot>, keys: bool, pressed: Option<Spot>, mouse: (f32, f32),
    /// What the switch was asked for, and until when that counts more than what the adapter says.
    wish: Option<(bool, f64)>,
    fading: Option<f64>,
}
/// On the thread of the bar.
pub fn open<M: Send + 'static>(near: &Sheet<M>, app: AppHandle, l: Laid, end: impl Fn(End) + Send + 'static) -> Result<Sheet<Msg>, String> {
    let window = l.window;
    let look = Look2 { title: "Wi-Fi", topmost: true, through: false, focusable: true, class: "MacIntoPcSlip" };
    let s = near.beside(look, move |s: &Sheet<Msg>| {
        let (me, mut x) = (s.clone(), Air::new(l, Some(app), Box::new(end)));
        x.watch = follow(move |n| me.send(Msg::News(n)));
        x
    })?;
    s.place(window.x, window.y, window.w, window.h);
    s.show(true);
    slip::keys(s.hwnd() as i64);
    Ok(s)
}

impl Air {
    fn new(l: Laid, app: Option<AppHandle>, end: Box<dyn Fn(End) + Send>) -> Air {
        let forced = if app.is_some() { Forced::now() } else { None };
        let mut a = Air { l, app, end, forced, watch: None, plan: Plan::default(), scroll: 0., hot: None, keys: false, pressed: None, mouse: (-1., -1.), wish: None, fading: None };
        a.plan = a.planned();
        a
    }
    fn around(&self) -> &Around { &self.l.news.around }
    /// Whether there is anything to switch.
    fn can(&self) -> bool { !matches!(self.around().state, Reach::None | Reach::Stopped) }
    fn on(&self) -> bool { self.can() && self.wish.map_or(is_on(self.around()), |w| w.0) }
    /// Just switched on: until the adapter agrees, it looks for networks.
    fn planned(&self) -> Plan { plan(self.around(), self.on(), self.l.news.looking || self.wish.is_some(), self.l.most) }

    // ---------- where things are: css px from the corner of the sheet ----------
    fn number(n: &Net) -> u64 { number_of(("net", &n.name)) }
    fn net(&self, id: u64) -> Option<&Net> { self.around().nets.iter().find(|n| Air::number(n) == id) }
    fn spot_of(&self, b: &Bit) -> Option<Spot> { match b { Bit::Net(i) => Some(Spot::Net(Air::number(self.around().nets.get(*i)?))), Bit::Cable(_) => Some(Spot::Cable), Bit::Place => Some(Spot::Place), _ => None } }
    /// Everything that can be pressed, from above. What is scrolled away has its place there, outside of the list.
    fn spots(&self) -> Vec<(Spot, R)> {
        let l = self.plan.list;
        let mut all = if !self.can() { vec![] } else { vec![(Spot::Switch, R::new(WIDE - 16. - 36., PAD + 7., 36., 16.))] };
        all.extend(self.plan.bits.iter().filter_map(|(b, y, h)| Some((self.spot_of(b)?, R::new(l.x, l.y + y - self.scroll, l.w, *h)))));
        all.push((Spot::More, self.plan.more));
        all
    }
    fn at(&self, x: f32, y: f32) -> Option<Spot> {
        let (x, y) = (x - self.l.at.x, y - self.l.at.y);
        self.spots().into_iter().find(|(s, r)| match s { Spot::Switch => r.inset(-4.).has(x, y), Spot::More => r.has(x, y), _ => r.has(x, y) && self.plan.list.has(x, y) }).map(|s| s.0)
    }

    // ---------- drawing ----------
    fn draw(&self, c: &mut Canvas) {
        let (l, d) = (&self.l, dress(&self.l.pane, self.forced));
        glass::lay(c, l.at, ROUND, &l.pane);
        c.save();
        c.translate(l.at.x, l.at.y);
        c.crisp(true);
        if let Some(f) = self.forced { let r = R::new(0., 0., l.at.w, l.at.h); c.fill(r, ROUND, f.canvas); c.stroke(r, ROUND, 1., f.border); }
        c.text("Wi-Fi", &TITLE, R::new(16., PAD, 200., TOP), d.ink, Align::Left);
        let font = Font::new(13., if d.dark { 400 } else { 500 }).em(-0.02);
        let rule = |c: &mut Canvas, y: f32| c.fill(R::new(16., y + 5., WIDE - 32., 1.), 0., d.rule);
        rule(c, PAD + TOP);
        let p = &self.plan;
        if p.list.h > 0. {
            c.save();
            c.clip(p.list, 0.);
            for (b, y, h) in &p.bits {
                let r = R::new(p.list.x, p.list.y + y - self.scroll, p.list.w, *h);
                if !r.meets(&p.list) { continue; }
                match b {
                    Bit::Cable(on) => self.cable(c, *on, r, &font, &d),
                    Bit::Head(t) => { c.text(t, &GROUP, R::new(16., r.y + 5., r.w - 22., 14.), d.quiet, Align::Left); }
                    Bit::Grey(t) => { c.lines(t, &font.line(16.), R::new(16., r.y + 4., WIDE - 32., r.h - 8.), d.quiet, Align::Left, 2); }
                    Bit::Place => self.words(c, "Location Settings\u{2026}", Spot::Place, r, &font, &d),
                    Bit::Net(i) => if let Some(n) = self.around().nets.get(*i) { self.row(c, n, r, &font, &d); },
                }
            }
            c.restore();
            if p.tall > p.list.h + 0.5 {
                // As in a menu that is higher than the screen.
                let long = (p.list.h * p.list.h / p.tall).max(24.);
                c.fill(R::new(WIDE - 7., p.list.y + 2. + (p.list.h - long) * self.scroll / (p.tall - p.list.h), 5., long - 4.), 2.5, d.ink.a(0.34));
            }
            rule(c, p.list.bottom());
        }
        self.words(c, "Wi-Fi Settings\u{2026}", Spot::More, p.more, &font, &d);
        if let Some((_, r)) = self.spots().into_iter().find(|s| s.0 == Spot::Switch) {
            let on = self.on();
            c.fill(r, 8., if on { l.lit } else { d.track });
            if self.forced.is_some() { c.stroke(r, 8., 1., d.ink); }
            c.fill(R::new(r.x + if on { 13. } else { 2. }, r.y + 2., 21., 12.), 6., Colour::WHITE);
            if self.keys && self.hot == Some(Spot::Switch) { c.stroke_out(r.inset(-1.), 9., 3., l.tint.a(0.6)); }
        }
        c.restore();
    }
    /// The mark under a line, and the colour of its words then.
    fn mark(&self, c: &mut Canvas, s: Spot, r: R) -> Option<Colour> {
        if self.hot != Some(s) { return None; }
        c.fill(r, 7., self.l.lit);
        Some(Colour::WHITE)
    }
    fn words(&self, c: &mut Canvas, t: &str, s: Spot, r: R, font: &Font, d: &Dress) {
        let ink = self.mark(c, s, r).unwrap_or(d.ink);
        c.text(t, font, R::new(16., r.y + 4., r.w - 22., 16.), ink, Align::Left);
    }
    /// The disc of a row, full when it is connected, and what its sign needs: the middle and the ink.
    fn disc(&self, c: &mut Canvas, on: bool, lit: Option<Colour>, r: R, d: &Dress) -> (f32, f32, Colour) {
        let (x, y) = (r.x + 10. + 13., r.y + r.h / 2.);
        let (disc, sign) = match (on, lit) { (true, None) => (self.l.lit, Colour::WHITE), (true, _) => (Colour::WHITE, self.l.lit), (_, None) => (d.track, d.ink), (_, Some(w)) => (w.a(0.24), w) };
        c.circle(x, y, 13., disc);
        (x, y, sign)
    }
    fn cable(&self, c: &mut Canvas, on: bool, r: R, font: &Font, d: &Dress) {
        let lit = self.mark(c, Spot::Cable, r);
        let (x, y, sign) = self.disc(c, on, lit, r, d);
        c.symbol("ethernet", 16., x, y, sign);
        c.text("Ethernet", font, R::new(r.x + 44., r.y, 120., r.h), lit.unwrap_or(d.ink), Align::Left);
        c.text(if on { "Connected" } else { "Not Connected" }, &SMALL, R::new(WIDE - 16. - 110., r.y, 110., r.h), lit.unwrap_or(d.quiet), Align::Right);
    }
    fn row(&self, c: &mut Canvas, n: &Net, r: R, font: &Font, d: &Dress) {
        let lit = self.mark(c, Spot::Net(Air::number(n)), r);
        let (x, y, sign) = self.disc(c, n.connected, lit, r, d);
        // The waves that are missing stay faint.
        if n.bars < 4 { c.symbol("wifi", 15., x, y, sign.a(0.3)); }
        c.symbol(fan(n.bars), 15., x, y, sign);
        let (right, quiet) = (WIDE - 16., lit.unwrap_or(d.quiet));
        let room = match self.way(n) {
            Some(t) => { c.text(t, &SMALL, R::new(right - 110., r.y, 110., r.h), quiet, Align::Right); c.measure(t, &SMALL) + 10. }
            None if n.secure => { c.symbol("lock", 11., right - 5.5, y, quiet); 21. }
            None => 0.,
        };
        c.text(&n.name, font, R::new(r.x + 44., r.y, right - room - r.x - 44., r.h), lit.unwrap_or(d.ink), Align::Left);
    }
    /// What a click on this row has come to so far.
    fn way(&self, n: &Net) -> Option<&'static str> { self.l.news.joining.as_ref().filter(|j| j.0 == n.name).map(|j| if j.1 { "Couldn\u{2019}t Connect" } else { "Connecting\u{2026}" }) }
    fn said(&self, n: &Net) -> String {
        let way = self.way(n).map(|w| format!(", {w}")).unwrap_or_default();
        format!("{}{way}{}{}, {} of 4 bars", n.name, if n.connected { ", connected" } else { "" }, if n.secure { ", secured" } else { "" }, n.bars)
    }

    // ---------- what happens ----------
    fn leave(&mut self, e: End, s: &Sheet<Msg>) {
        if self.fading.is_some() { return; }
        self.watch = None; // its thread ends now and not with the fade
        (self.end)(e);
        self.fading = Some(now());
        s.after(if asked::still() { 0. } else { FADE }, Msg::Go);
        s.redraw();
    }
    fn choose(&self, p: Spot) -> Do {
        let open = |to, sorry| Do::End(End::Launch(to, sorry));
        match p {
            Spot::Switch => Do::Flip(!self.on()),
            Spot::More => open("ms-settings:network-wifi", "Wi-Fi Settings could not open."),
            Spot::Cable => open("ms-settings:network-ethernet", "Ethernet Settings could not open."),
            Spot::Place => open("ms-settings:privacy-location", "Location Settings could not open."),
            Spot::Net(id) => match self.net(id) {
                // On the Mac a click here disconnects. That happens too easily by accident.
                Some(n) if n.connected => Do::Nothing,
                Some(n) if n.known => if self.l.news.joining.as_ref().is_some_and(|j| j.0 == n.name && !j.1) { Do::Nothing } else { Do::Join(n.name.clone()) },
                Some(_) => open("ms-availablenetworks:", "The list of networks could not open."),
                None => Do::Nothing,
            },
        }
    }
    fn run(&mut self, p: Spot, s: &Sheet<Msg>) {
        match self.choose(p) {
            Do::Nothing => {}
            Do::End(e) => self.leave(e, s),
            Do::Join(name) => if let Some(w) = &self.watch { w.join(&name); self.l.news.joining = Some((name, false)); s.redraw(); },
            Do::Flip(on) => {
                let (Some(app), me) = (self.app.clone(), s.clone()) else { return };
                if !crate::background::aside(move || me.send(Msg::Went(flip(&app, on)))) { return; }
                (self.wish, self.l.news.joining) = (Some((on, now() + HOLD)), None);
                s.after(HOLD + 20., Msg::Late);
                self.fit(s);
            }
        }
    }
    /// Other lines: the sheet becomes as high as they need, over the same picture.
    fn fit(&mut self, s: &Sheet<Msg>) { if self.fitted() { let w = self.l.window; s.place(w.x, w.y, w.w, w.h); } s.redraw(); }
    fn fitted(&mut self) -> bool {
        let was = self.plan.h;
        self.plan = self.planned();
        self.roll(0.);
        if self.keys { if self.hot.is_some_and(|h| !self.spots().iter().any(|s| s.0 == h)) { self.hot = None; } } else { self.hot = self.at(self.mouse.0, self.mouse.1); }
        if was == self.plan.h { return false; }
        let k = self.l.scale;
        self.l.at.h = (self.plan.h * k).round() / k;
        self.l.pane = glass::pane(self.l.ground.as_ref(), self.l.at.w, self.l.at.h, ROUND, k, &sort(), &self.l.wish);
        self.l.window.h = ((self.plan.h + ROOM.1 + ROOM.2) * k).round() as i32;
        true
    }
    fn roll(&mut self, by: f32) { self.scroll = (self.scroll + by).clamp(0., (self.plan.tall - self.plan.list.h).max(0.)); }
    fn news(&mut self, n: News, s: &Sheet<Msg>) {
        let was = self.l.news.joining.take();
        self.l.news = n;
        if self.wish.is_some_and(|w| w.0 == is_on(self.around()) || now() >= w.1) { self.wish = None; }
        // How it ended is seen in the row; a screen reader is told.
        if let Some((name, false)) = was { match &self.l.news.joining { None if self.around().nets.iter().any(|n| n.connected && n.name == name) => spoken::say(s.hwnd(), &format!("Connected to {name}")), Some((_, true)) => spoken::say(s.hwnd(), "Couldn\u{2019}t Connect"), _ => {} } }
        self.fit(s);
    }
    /// The mark goes one on, round and round, and stays in sight.
    fn step(&mut self, by: i32) {
        let all = self.spots();
        let i = self.hot.and_then(|h| all.iter().position(|s| s.0 == h));
        let n = all.len() as i32;
        let i = match (i, by) { (_, i32::MIN) => 0, (_, i32::MAX) => n - 1, (None, 1..) => 0, (None, _) => n - 1, (Some(i), _) => (i as i32 + by).rem_euclid(n) } as usize;
        (self.hot, self.keys) = (Some(all[i].0), true);
        let (r, l) = (all[i].1, self.plan.list);
        if matches!(all[i].0, Spot::Cable | Spot::Net(_) | Spot::Place) {
            // The head over the first row comes along.
            let top = r.y - l.y - if self.plan.bits.iter().any(|b| matches!(b.0, Bit::Head(_)) && (b.1 + b.2 - self.scroll - (r.y - l.y)).abs() < 0.5) { HEAD } else { 0. };
            if top < 0. { self.roll(top); } else if r.bottom() > l.bottom() { self.roll(r.bottom() - l.bottom()); }
        }
    }
    fn key(&mut self, vk: u16, shift: bool, s: &Sheet<Msg>) {
        match vk {
            27 => return self.leave(End::Gone, s),
            // Left and right go to the menu beside this one.
            0x25 => return self.leave(End::Turn(-1), s),
            0x27 => return self.leave(End::Turn(1), s),
            0x26 => self.step(-1), 0x28 => self.step(1), 9 => self.step(if shift { -1 } else { 1 }), 0x24 => self.step(i32::MIN), 0x23 => self.step(i32::MAX),
            13 | 32 => if let Some(p) = self.hot { self.run(p, s); },
            _ => return,
        }
        s.redraw();
    }
}
/// The same signs as in the bar.
fn fan(bars: u8) -> &'static str { match bars { ..=1 => "wifi1", 2 => "wifi2", 3 => "wifi3", _ => "wifi" } }

impl Face for Air {
    type Msg = Msg;
    fn names(&self) -> Vec<Name> {
        let (l, at) = (self.plan.list, self.l.at);
        let mut out = vec![Name::window(Role::Group, "Wi-Fi")];
        if self.fading.is_some() { return out; }
        let n = |s: Spot, r: R, role, text: String| Name::new(number_of(format!("{s:?}")), role, r.moved(at.x, at.y), text).here(self.hot == Some(s));
        let spots = self.spots();
        for (s, r) in spots.iter().filter(|s| s.0 == Spot::Switch) { out.push(n(*s, *r, Role::Button, "Wi-Fi".into()).on(self.on())); }
        for (b, y, h) in &self.plan.bits {
            // What is scrolled away is read all the same, and pressed through `act`.
            let r = R::new(l.x, l.y + y - self.scroll, l.w, *h).cut(&l);
            match (b, self.spot_of(b)) {
                (Bit::Net(i), Some(s)) => { let net = &self.around().nets[*i]; out.push(n(s, r, Role::Button, self.said(net)).press(!net.connected)); }
                (Bit::Cable(on), Some(s)) => out.push(n(s, r, Role::Button, format!("Ethernet, {}connected", if *on { "" } else { "not " }))),
                (Bit::Place, Some(s)) => out.push(n(s, r, Role::Button, "Location Settings\u{2026}".into())),
                (Bit::Head(t) | Bit::Grey(t), _) => out.push(Name::new(number_of(t), Role::Text, r.moved(at.x, at.y), *t)),
                _ => {}
            }
        }
        out.push(n(Spot::More, self.plan.more, Role::Button, "Wi-Fi Settings\u{2026}".into()));
        out
    }
    fn act(&mut self, id: u64, a: Act, s: &Sheet<Msg>) -> bool {
        if self.fading.is_some() { return true; }
        let Some((p, _)) = self.spots().into_iter().find(|p| number_of(format!("{:?}", p.0)) == id).filter(|_| a == Act::Press) else { return false };
        self.run(p, s);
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
                // A list that moves under a still mouse must not take the mark from the keys.
                if std::mem::replace(&mut self.mouse, (x, y)) == (x, y) { return; }
                let hot = self.at(x, y);
                if hot != self.hot || self.keys { (self.hot, self.keys) = (hot, false); s.redraw(); }
            }
            Input::Leave => { self.mouse = (-1., -1.); if !self.keys && self.hot.take().is_some() { s.redraw(); } }
            Input::Down { x, y, button: 0, .. } => {
                self.pressed = self.at(x, y);
                // Beside the sheet, in its shadow: a click there closes it, as everywhere else.
                if self.pressed.is_none() && !self.l.at.has(x, y) { self.leave(End::Gone, s); }
            }
            Input::Up { x, y, button: 0 } => if let Some(p) = self.pressed.take().filter(|p| self.at(x, y) == Some(*p)) { self.run(p, s); },
            Input::Wheel { by, x, y } if self.plan.tall > self.plan.list.h => { self.mouse = (x, y); self.roll(by * 2. * ROW); (self.hot, self.keys) = (self.at(x, y), false); s.redraw(); }
            Input::Key { vk, shift, alt: false, .. } => self.key(vk, shift, s),
            Input::Lost => self.pressed = None,
            _ => {}
        }
    }
    fn told(&mut self, m: Msg, s: &Sheet<Msg>) {
        match m {
            Msg::Go => { self.watch = None; self.fading = Some(f64::MIN); s.close(); }
            _ if self.fading.is_some() => {}
            Msg::News(n) => self.news(n, s),
            // The list of an adapter that has just been switched on comes some seconds later.
            Msg::Went(Ok(())) => if let Some(w) = &self.watch { w.again(); },
            Msg::Went(Err(e)) => { self.wish = None; (self.end)(End::Sorry(super::words::why(&e, "Wi-Fi did not change."))); self.fit(s); }
            Msg::Late => if self.wish.is_some_and(|w| now() >= w.1) { self.wish = None; self.fit(s); },
        }
    }
    fn message(&mut self, m: u32, w: usize, _: isize, s: &Sheet<Msg>) -> Option<isize> {
        // Another window has the keys now. Alt+F4.
        if (m == WM_ACTIVATE && w as u32 & 0xffff == WA_INACTIVE) || m == WM_CLOSE { self.leave(End::Gone, s); }
        None
    }
}

#[cfg(test)]
#[path = "wifi_tests.rs"]
mod tests;
