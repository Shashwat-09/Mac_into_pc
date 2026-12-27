//! The moving wallpaper, drawn here and not by a page: the four scenes with the graphics chip, and pictures and films of the user.
//!
//! wallpaper.rs says what is wanted, when it moves, and where the window lies. In here one thread draws (`Painter`) and one has the window
//! (`sheet`). Whatever is seen, the chip has drawn: Windows shows nothing else in there. Ten seconds after a scene came to rest its layers
//! are given back, and only the picture on the screen is kept. When it moves again the layers are made anew for the same second, so that
//! nobody sees the change. With a film it is the same: its decoder goes, and begins again at the same second. Where there is no chip, or it
//! is lost, the colours of the scene stand there, and it is tried again.
use std::{path::PathBuf, sync::{mpsc::{channel, Receiver, RecvTimeoutError, Sender}, Arc, Mutex}, time::{Duration, Instant}};
use image::RgbImage;
use vt_win::Rect;
use windows::core::{Error, Result};
use windows::Win32::Foundation::{E_FAIL, HWND};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};

use crate::{background::guard, state::{lock, log}};
use chip::{Chip, Code, Layer, Screen, View};
use film::Lab;
use flow::{Flow, Pace};
use reel::{Reel, Seen};
use scenes::Scene;
use sheet::Sheet;

mod chip;
mod film;
mod flow;
mod reel;
mod scenes;
mod sheet;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod film_tests;

pub use flow::Says;

#[derive(Debug, Clone, PartialEq)]
pub enum Art { Scene(String), Picture(PathBuf), Film(PathBuf) }
/// `v`: of `wallpaper_state`.
#[derive(Debug, Clone, PartialEq)]
pub struct Order { pub art: Art, pub v: u64, pub dark: bool, pub says: Says }
/// `Still`: a small JPEG of what is on the desktop now, for those who need the wallpaper as a picture. `Failed`: nobody here can read
/// this picture or play this film.
#[derive(Debug)]
pub enum Heard { Still(u64, Vec<u8>), Failed(u64) }

pub enum Msg { Order(Order), Shown(bool), Size, Again, Ask(Box<dyn FnOnce(bool) + Send>), Ready(Ready), End(Sender<()>) }
pub enum Ready { Code(&'static Scene, std::result::Result<Code, String>), Picture(Face, (u32, u32), Option<RgbImage>), Reel(Face, f64, std::result::Result<Box<Reel>, String>), Seam(Face, std::result::Result<Box<Reel>, String>) }

/// At 30 pictures a second.
const FRAME: f64 = 1.0 / 30.0;
/// So long it rests before the layers are given back.
const KEEP: f64 = 10.0;
/// One wallpaper goes over into the next, and the first one comes up.
const FADE: f64 = 0.8;
const RISE: f64 = 0.5;
/// Of the small picture for others.
const STILL: u32 = 960;

/// Asks for the second and the hour of the scene, from any thread.
pub type Second = Box<dyn Fn() -> Option<(f64, f64)> + Send>;

pub struct Wall { sheet: Sheet, to: Sender<Msg>, moment: Arc<Mutex<Option<(f64, f64)>>> }
impl Wall {
    /// Hidden until somebody puts it on the desktop. `hear` is called from the thread that draws: it must not take long.
    pub fn open(at: Rect, first: Order, hear: impl Fn(Heard) + Send + 'static) -> std::result::Result<Wall, String> {
        let (to, rx) = channel();
        let sheet = Sheet::open(at, to.clone())?;
        let moment = Arc::new(Mutex::new(None));
        let _ = to.send(Msg::Order(first));
        let (me, place) = (to.clone(), moment.clone());
        let started = std::thread::Builder::new().name("wallpaper-draws".into()).spawn(move || {
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
            if guard(|| Painter::new(sheet, me, place, Box::new(hear)).run(&rx)).is_none() { log("the thread of the wallpaper has stopped"); }
        });
        if let Err(e) = started { sheet.close(); return Err(e.to_string()); }
        Ok(Wall { sheet, to, moment })
    }
    pub fn hwnd(&self) -> i64 { self.sheet.hwnd().0 as i64 }
    pub fn tell(&self, o: Order) { let _ = self.to.send(Msg::Order(o)); }
    /// Does a whole picture stand there? The answer never comes when it hangs or has stopped.
    pub fn ask(&self, answer: impl FnOnce(bool) + Send + 'static) { let _ = self.to.send(Msg::Ask(Box::new(answer))); }
    /// The PC or its screen came back: what failed is tried again at once.
    pub fn again(&self) { let _ = self.to.send(Msg::Again); }
    /// Tells the second and hour of the scene; None for pictures, and while only its colours are there.
    pub fn second(&self) -> Second { let m = self.moment.clone(); Box::new(move || *lock(&m)) }
    /// Off the desktop first. Waits a little for the chip.
    pub fn close(self) {
        let (done, gone) = channel();
        if self.to.send(Msg::End(done)).is_ok() && gone.recv_timeout(Duration::from_secs(3)) == Err(RecvTimeoutError::Timeout) { log("the wallpaper does not stop drawing"); }
        self.sheet.close();
    }
}

/// What tells one wallpaper from another. The same scene in another light is another one.
#[derive(Debug, Clone, PartialEq)]
pub struct Face { art: Art, v: u64, dark: bool }
impl Face { fn of(o: &Order) -> Face { Face { art: o.art.clone(), v: o.v, dark: o.dark && matches!(o.art, Art::Scene(_)) } } }

/// What the chip draws. A picture that stands still, or the colours of a scene, are one layer.
enum Shows { Scene(Box<View>), Plain(Layer), Film(Box<Film>) }
/// `b`: the beginning again, opened a little before the end; it comes up over `a` while that runs out.
struct Film { a: Reel, b: Option<Reel>, asked: bool }
impl Film {
    /// Where the fade over the seam begins. None: there is no such fade.
    fn seam(&self) -> Option<f64> { self.a.info.length.filter(|_| self.a.info.soft).map(|l| l - FADE) }
    /// Nothing will ever change any more.
    fn done(&self) -> bool { self.a.over() && !self.a.info.soft }
    fn end(self) { for r in [Some(self.a), self.b].into_iter().flatten() { r.end(); } }
}
/// Being drawn, and not seen yet. `at`: where it begins; None: it takes the place of the same scene and goes on from there.
struct Next { view: View, face: Face, at: Option<Pace> }
/// `shows` is None while it rests: the picture is on the screen, and nothing can draw it. `before`: the picture that is going away over the
/// new one, and since when. `used`: when it last drew something. The chip stands last: it must be the last to go, or it keeps what the
/// others leave.
struct Live { shows: Option<Shows>, next: Option<Next>, screen: Option<(Screen, HWND)>, before: Option<(Layer, f64)>, used: f64, chip: Chip }
impl Live { fn new(chip: Chip, now: f64) -> Live { Live { shows: None, next: None, screen: None, before: None, used: now, chip } } }

/// So long before the end of a film its beginning is opened again.
const LEAD: f64 = 2.0;
/// So long after a decoder has begun, what it needed for that is given back: 12 MB. A fade is over by then.
const TIDY: f64 = 1.0;

/// How often layers were given back, for tests. And which picture of a film was shown when: its own time, and ours.
#[cfg(test)]
static GIVEN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
#[cfg(test)]
static SHOWN: Mutex<Vec<(f64, Instant)>> = Mutex::new(Vec::new());

struct Painter {
    sheet: Sheet,
    me: Sender<Msg>,
    moment: Arc<Mutex<Option<(f64, f64)>>>,
    hear: Box<dyn Fn(Heard) + Send>,
    zero: Instant,
    order: Option<Order>,
    flow: Flow,
    pace: Pace,
    shown: bool,
    /// It has come up since it is shown.
    risen: bool,
    /// What stands there now, and for which size of the window it was made. `flat`: only the colours of the scene.
    face: Option<Face>,
    fit: (u32, u32),
    flat: bool,
    /// What stands there is a film, or a picture that moves.
    reels: bool,
    /// What is on the screen is a mixture of the end and the beginning of a film: it fades into what comes next.
    mixed: bool,
    /// It shall show another second than it does.
    stale: bool,
    /// The next wallpaper begins there and not by the clock.
    begin: Option<(f64, Option<f64>)>,
    live: Option<Live>,
    /// The chip before, lost or no longer the right one. Its picture stays until the new one has drawn.
    old: Option<Live>,
    code: Option<(&'static str, Code)>,
    /// A thread is at work for this one: it compiles the scene, or reads the picture.
    busy: Option<Face>,
    /// This picture cannot be read.
    bad: Option<Face>,
    /// Where a film was when its chip was lost.
    kept: Option<(Face, f64)>,
    /// When a film broke last.
    broke: Option<f64>,
    last: f64,
    /// So long the last turn of a film wanted to sleep.
    plan: f64,
    /// When what the opening of a film has left behind is given back.
    tidy: f64,
    due: f64,
    built: f64,
    fails: u32,
    again: f64,
}

/// 0 to 24.
fn clock() -> f64 { let t = unsafe { GetLocalTime() }; t.wHour as f64 + t.wMinute as f64 / 60.0 + t.wSecond as f64 / 3600.0 }
/// The same second everywhere: the clock screen begins where the wallpaper is.
fn second() -> f64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() % 7200.0) }
/// Slow, fast, slow.
fn soft(x: f64) -> f64 { let x = x.clamp(0.0, 1.0); x * x * (3.0 - 2.0 * x) }

impl Painter {
    fn new(sheet: Sheet, me: Sender<Msg>, moment: Arc<Mutex<Option<(f64, f64)>>>, hear: Box<dyn Fn(Heard) + Send>) -> Painter {
        Painter {
            sheet, me, moment, hear, zero: Instant::now(), order: None, flow: Flow::default(), pace: Pace::new(second(), clock()), shown: false, risen: false, face: None, fit: (0, 0), flat: false, reels: false, mixed: false,
            stale: false, begin: None, live: None, old: None, code: None, busy: None, bad: None, kept: None, broke: None, last: 0.0, plan: 0.0, tidy: f64::MAX, due: 0.0, built: 0.0, fails: 0, again: 0.0,
        }
    }
    fn now(&self) -> f64 { self.zero.elapsed().as_secs_f64() }

    fn run(mut self, rx: &Receiver<Msg>) {
        loop {
            let wait = self.turn();
            // Windows wakes a sleeper much more exactly than somebody who waits for a message.
            let mut m = if wait < 0.05 {
                std::thread::sleep(Duration::from_secs_f64(wait.max(0.0)));
                rx.try_recv().ok()
            } else {
                match rx.recv_timeout(Duration::from_secs_f64(wait.min(86400.0))) { Ok(m) => Some(m), Err(RecvTimeoutError::Timeout) => None, Err(RecvTimeoutError::Disconnected) => return self.leave() }
            };
            while let Some(now) = m {
                if let Msg::End(done) = now {
                    self.leave();
                    let _ = done.send(());
                    return;
                }
                self.hears(now);
                m = rx.try_recv().ok();
            }
        }
    }

    fn hears(&mut self, m: Msg) {
        match m {
            Msg::Order(o) => {
                let (now, face) = (self.now(), Face::of(&o));
                if let Some(b) = self.flow.told(o.says, now) {
                    if self.face.as_ref() == Some(&face) {
                        self.pace.seek(b.0, b.1);
                        (self.stale, self.due) = (true, 0.0);
                    } else {
                        self.begin = Some(b);
                        if let Some(n) = self.live.as_mut().and_then(|l| l.next.as_mut()) { if n.face == face { if let Some(p) = &mut n.at { p.seek(b.0, b.1); self.begin = None; } } }
                    }
                }
                self.order = Some(o);
                self.flow.go(now, &mut self.pace);
            }
            Msg::Shown(on) => (self.shown, self.risen) = (on, false),
            Msg::Size | Msg::End(_) => {} // the size is looked at in every turn
            Msg::Again => {
                (self.fails, self.again) = (0, 0.0);
                if self.live.as_ref().is_some_and(|l| !l.chip.weak && !l.chip.is_right()) { self.anew(); }
                // Another screen has another profile.
                vt_draw::screen::refresh();
                if self.live.as_mut().is_some_and(|l| l.chip.recolour()) { self.stale = true; }
            }
            Msg::Ask(answer) => {
                // Lost while it rested: nobody drew, so nobody noticed.
                if self.live.as_ref().is_some_and(|l| !l.chip.lives()) { self.anew(); }
                answer(self.face.is_some());
            }
            Msg::Ready(Ready::Code(s, made)) => {
                self.busy = None;
                match made { Ok(c) => self.code = Some((s.id, c)), Err(e) => self.lost(&format!("the scene cannot be drawn: {e}")) }
            }
            Msg::Ready(Ready::Reel(face, from, reel)) => {
                self.busy = None;
                if self.wanted().as_ref() != Some(&face) { return; }
                let same = self.face.as_ref() == Some(&face);
                if same && self.pace.t != from { return; } // it was told to go elsewhere meanwhile
                let reel = match reel { Ok(r) => r, Err(e) => return self.refuse(face, &e) };
                if !same { self.pace = Pace::new(from, 0.0); }
                self.flow.go(self.now(), &mut self.pace);
                self.fit = self.sheet.size();
                if let Err(e) = self.step_in(Shows::Film(Box::new(Film { a: *reel, b: None, asked: false })), face, false) { self.lost(&format!("the film does not come on the screen: {e}")); }
            }
            Msg::Ready(Ready::Seam(face, reel)) => {
                if self.face.as_ref() != Some(&face) { return; }
                let Some(Live { shows: Some(Shows::Film(f)), .. }) = &mut self.live else { return };
                match reel { Ok(r) => f.b = Some(*r), Err(e) => self.refuse(face, &e) }
            }
            Msg::Ready(Ready::Picture(face, size, p)) => {
                self.busy = None;
                if self.wanted().as_ref() != Some(&face) { return; }
                let Some(p) = p else { return self.refuse(face, "nobody here can read it") };
                self.fit = size; // also when it fails: tried again with `again`
                if let Err(e) = self.lay(&p, face, false) {
                    log(&format!("the picture does not come on the screen: {e}"));
                    self.later();
                    self.face = None;
                }
            }
        }
    }

    /// For the page, if anybody.
    fn refuse(&mut self, face: Face, why: &str) {
        log(&format!("the wallpaper cannot be shown: {why}"));
        (self.hear)(Heard::Failed(face.v));
        self.bad = Some(face);
    }
    fn wanted(&self) -> Option<Face> { self.order.as_ref().map(Face::of) }
    /// It is shown again, and what it showed before is given back.
    fn bare(&self) -> bool { self.shown && !self.risen && self.live.as_ref().is_none_or(|l| l.shows.is_none()) }

    /// Does what is due, and says for how many seconds it may sleep.
    fn turn(&mut self) -> f64 {
        let Some(face) = self.wanted() else { return f64::MAX };
        if self.shown && !self.risen && !self.bare() { self.rise(); }
        let (now, size) = (self.now(), self.sheet.size());
        let done = match &face.art {
            Art::Picture(path) | Art::Film(path) => {
                self.flow.look(now, &mut self.pace);
                let next = self.flow.next().map_or(f64::MAX, |t| (t - now).max(0.0));
                self.fetch(&face, path, size, now).and_then(|wait| Ok(self.frame(now)?.min(wait).min(next)))
            }
            Art::Scene(id) => {
                let still = self.flow.look(now, &mut self.pace);
                let built = self.build(scenes::find(id), &face, size, now);
                built.and_then(|wait| {
                    if still { self.still()?; sheet::trim(); }
                    let next = self.flow.next().map_or(f64::MAX, |t| (t - now).max(0.0));
                    Ok(self.frame(now)?.min(wait).min(next))
                })
            }
        };
        done.unwrap_or_else(|e| { self.lost(&format!("the graphics chip is gone: {e}")); 0.0 })
    }

    /// Has a picture read or a film opened when that is missing.
    fn fetch(&mut self, face: &Face, path: &std::path::Path, size: (u32, u32), now: f64) -> Result<f64> {
        let (fresh, there) = (self.face.as_ref() != Some(face), self.live.as_ref().and_then(|l| l.shows.as_ref()));
        let film = matches!(face.art, Art::Film(_)) || self.reels;
        let missing = fresh || self.stale || self.bare() || match there {
            Some(Shows::Film(_)) => false,
            _ => self.fit != size || (film && there.is_none() && self.risen && (self.pace.moves() || self.flow.warm())),
        };
        if !fresh && self.fit != size && matches!(there, Some(Shows::Film(_))) {
            self.fit = size;
            if self.risen { self.on_screen()?; }
        }
        if !missing || self.busy.is_some() || self.bad.as_ref() == Some(face) { return Ok(f64::MAX); }
        if now < self.again { return Ok(self.again - now); }
        self.any_chip(now)?;
        let from = if fresh { self.begin.take().map(|b| b.0).or(self.kept.take().filter(|k| k.0 == *face).map(|k| k.1)).unwrap_or(0.0).max(0.0) } else { self.pace.t };
        let (f, path, sure) = (face.clone(), path.to_path_buf(), matches!(face.art, Art::Film(_)));
        let chip = if sure { self.live.as_ref().and_then(|l| l.chip.adapter()) } else { None };
        self.errand(face.clone(), move || {
            if sure || reel::moves(&path) { return Ready::Reel(f, from, guard(|| Reel::open(&path, from, sure, chip.and_then(|a| Lab::open(&a).ok())).map(Box::new)).unwrap_or_else(|| Err("it stopped".into()))); }
            Ready::Picture(f, size, guard(|| sheet::load(&path, size)).flatten())
        });
        Ok(f64::MAX)
    }

    fn errand(&mut self, face: Face, f: impl FnOnce() -> Ready + Send + 'static) {
        let me = self.me.clone();
        if std::thread::Builder::new().name("wallpaper-reads".into()).spawn(move || { let _ = me.send(Msg::Ready(f())); }).is_ok() { self.busy = Some(face); }
    }

    /// One bit of what is missing for the scene that is wanted, while the old one goes on.
    fn build(&mut self, scene: &'static Scene, face: &Face, size: (u32, u32), now: f64) -> Result<f64> {
        let fresh = self.face.as_ref() != Some(face);
        let there = !fresh && matches!(&self.live, Some(Live { shows: Some(Shows::Scene(v)), .. }) if v.window == size);
        let needed = fresh || self.flat || self.stale || self.bare() || (self.risen && (self.fit != size || self.pace.moves() || self.flow.warm()));
        if there || !needed { return Ok(f64::MAX); }
        if now < self.again { return Ok(self.again - now); }
        let Some((_, code)) = self.code.as_ref().filter(|c| c.0 == scene.id) else {
            if self.busy.is_none() { self.errand(face.clone(), move || Ready::Code(scene, guard(|| chip::compile(scene)).unwrap_or_else(|| Err("the compiler stopped".into())))); }
            return Ok(f64::MAX);
        };
        if self.live.as_ref().is_none_or(|l| l.chip.weak || !l.chip.lives()) {
            let before = self.live.replace(Live::new(Chip::open()?, now));
            aside(self.sheet, &mut self.old, before);
        }
        let Some(live) = &mut self.live else { return Ok(0.0) };
        if live.next.as_ref().is_none_or(|n| n.face != *face || n.view.window != size) {
            live.next = None; // its room first
            let at = fresh.then(|| {
                // In another light it goes on from the second that is seen now.
                let same = self.face.as_ref().is_some_and(|f| f.art == face.art && f.v == face.v);
                let (t, hour) = self.begin.take().unwrap_or((if same { self.pace.t } else { second() }, None));
                Pace::new(t, hour.unwrap_or_else(clock))
            });
            live.next = Some(Next { view: View::new(&live.chip, scene, code, size, face.dark)?, face: face.clone(), at });
        }
        live.used = now;
        let ready = live.next.as_mut().map_or(Ok(false), |n| { let p = n.at.unwrap_or(self.pace); n.view.prepare(&mut live.chip, p.t, p.hour) })?;
        if !ready { return Ok(0.0005); }
        let Some(next) = live.next.take() else { return Ok(0.0) };
        if let Some(at) = next.at { self.pace = at; self.flow.go(now, &mut self.pace); }
        self.fit = size;
        if self.step_in(Shows::Scene(Box::new(next.view)), next.face, false)? { self.still()?; }
        Ok(0.0)
    }

    /// Without a chip Windows draws with the processor: good for a picture that stands still.
    fn any_chip(&mut self, now: f64) -> Result<()> {
        if self.live.as_ref().is_none_or(|l| l.chip.weak || !l.chip.lives()) {
            let new = match Chip::open() {
                Ok(c) => Some(c),
                Err(_) if self.live.as_ref().is_some_and(|l| l.chip.lives()) => None,
                Err(_) => Some(Chip::weak()?),
            };
            if let Some(c) = new { let before = self.live.replace(Live::new(c, now)); aside(self.sheet, &mut self.old, before); }
        }
        Ok(())
    }
    /// A picture that is one layer.
    fn lay(&mut self, p: &RgbImage, face: Face, flat: bool) -> Result<()> {
        let now = self.now();
        self.any_chip(now)?;
        let Some(live) = &mut self.live else { return Ok(()) };
        (live.next, live.used) = (None, now);
        let layer = live.chip.hand_over(&sheet::to_bgra(p), p.width(), p.height())?;
        self.step_in(Shows::Plain(layer), face, flat).map(|_| ())
    }

    /// The new one is ready: it takes the place of what stands there. True: that was another picture.
    fn step_in(&mut self, shows: Shows, face: Face, flat: bool) -> Result<bool> {
        let now = self.now();
        let other = std::mem::take(&mut self.mixed) || flat || self.flat || self.face.as_ref() != Some(&face);
        let before = if other && self.risen { self.on_it_now() } else { None };
        let Some(live) = &mut self.live else { return Ok(false) };
        let mut shows = shows;
        if let Shows::Film(f) = &mut shows { f.a.go(&live.chip, self.pace.t)?; }
        self.reels = matches!(shows, Shows::Film(_));
        (live.before, live.shows) = (before.map(|b| (b, now)), Some(shows));
        (self.face, self.flat, self.stale, self.built, self.due) = (Some(face), flat, false, now, 0.0);
        (self.last, self.plan, self.tidy) = (now, 0.0, now + TIDY);
        self.tell_moment();
        if self.risen { self.on_screen()?; }
        sheet::trim();
        Ok(other)
    }

    /// What is on the screen now, whoever has drawn it.
    fn on_it_now(&self) -> Option<Layer> {
        let live = self.live.as_ref()?;
        if let Some((s, _)) = &live.screen { return s.last(&live.chip).ok(); }
        let old = self.old.as_ref()?;
        let l = old.screen.as_ref()?.0.last(&old.chip).ok()?;
        live.chip.hand_over(&old.chip.read(&l, 4).ok()?, l.w, l.h).ok()
    }

    fn tell_moment(&self) {
        let now = match self.face.as_ref().filter(|_| !self.flat).map(|f| &f.art) {
            Some(Art::Scene(_)) => Some((self.pace.t, self.pace.hour)),
            Some(Art::Film(_)) => match self.live.as_ref().and_then(|l| l.shows.as_ref()) {
                Some(Shows::Film(f)) => Some((match (f.seam(), f.a.info.length) {
                    (Some(s), _) if self.pace.t > s && f.b.is_some() => self.pace.t - s,
                    (None, Some(l)) => self.pace.t.rem_euclid(l),
                    _ => self.pace.t,
                }, 0.0)),
                _ => return, // it rests, and stands where it stood
            },
            _ => None,
        };
        *lock(&self.moment) = now;
    }

    fn draw(&mut self, now: f64) -> Result<()> {
        let Some(Live { chip, shows: Some(shows), screen: Some((screen, _)), before, .. }) = &mut self.live else { return Ok(()) };
        match shows { Shows::Scene(v) => v.draw(chip, screen, self.pace.t, self.pace.hour)?, Shows::Plain(l) => chip.lay(l, screen)?, Shows::Film(f) => {
            let k = f.seam().map_or(0.0, |s| ((self.pace.t - s) / FADE).clamp(0.0, 1.0));
            for (r, much) in [(Some(&f.a), 1.0), (f.b.as_ref(), k)] { if let Some((r, p)) = r.and_then(|r| Some((r, r.plates.now()?))) { if much > 0.0 { chip.project(p, &r.info, screen, much)?; } } }
        } }
        if let Some((l, since)) = before {
            let left = 1.0 - soft((now - *since) / FADE);
            if left > 0.0 { chip.lay_over(l, screen, left)?; } else { *before = None; }
        }
        screen.show(chip)
    }

    /// Draws what there is. The child of another chip is shown over the one before, and only then that goes.
    fn on_screen(&mut self) -> Result<()> {
        let now = self.now();
        let Some(live) = &mut self.live else { return Ok(()) };
        let size = match &live.shows { Some(Shows::Scene(v)) => v.full, Some(Shows::Plain(l)) => (l.w, l.h), Some(Shows::Film(f)) => chip::size_of_film(&f.a.info, self.fit, &live.chip), None => return Ok(()) };
        if let Some((s, _)) = &mut live.screen {
            if (s.w, s.h) != size { s.resize(&live.chip, size)?; }
            self.draw(now)?;
            if !self.risen { self.arrive(); }
            return Ok(());
        }
        let child = self.sheet.child().ok_or_else(|| Error::new(E_FAIL, "no window for the scene"))?;
        match Screen::new(&live.chip, child, size) {
            Ok(s) => live.screen = Some((s, child)),
            Err(e) => { self.sheet.drop_child(child); return Err(e); }
        }
        self.draw(now)?;
        self.arrive();
        if self.old.is_some() { std::thread::sleep(Duration::from_millis(100)); } // to be sure: Windows' picture is right below
        if let Some(l) = self.old.take() { go(self.sheet, l); }
        Ok(())
    }

    fn arrive(&mut self) { if let Some(Live { chip, screen: Some((s, _)), .. }) = &mut self.live { s.arrive(chip); } }

    /// The next picture of a moving scene when it is due. While nothing moves, the time until its layers go.
    fn frame(&mut self, now: f64) -> Result<f64> {
        let Some(live) = &mut self.live else { return Ok(f64::MAX) };
        let runs = match &live.shows { Some(Shows::Scene(_)) => self.pace.moves() || self.stale, Some(Shows::Film(f)) => self.pace.moves() && !live.chip.weak && !f.done(), _ => false };
        if self.risen && live.shows.is_some() && (runs || live.before.is_some()) {
            live.used = now;
            if matches!(live.shows, Some(Shows::Film(_))) { return self.play(now, runs); }
            if now + 0.001 < self.due { return Ok(self.due - now); }
            let gap = now - self.last;
            if runs && self.pace.moves() { self.pace.step(if gap > 0.2 { FRAME } else { gap.min(0.1) }, clock()); }
            self.last = now;
            self.due = if now - self.due > FRAME { now + FRAME } else { self.due + FRAME };
            self.stale = false;
            self.draw(now)?;
            self.tell_moment();
            return Ok((self.due - self.now()).max(0.0));
        }
        if live.shows.is_none() && live.next.is_none() || (self.risen && self.flow.warm()) { live.used = now; return Ok(f64::MAX); }
        // A picture that stands on the screen is not needed once more; reading it left 60 MB behind.
        let left = live.used + if matches!(live.shows, Some(Shows::Plain(_))) && self.risen { 0.0 } else { KEEP } - now;
        if left > 0.0 { return Ok(left); }
        // The picture stays on the screen, and what drew it goes.
        if let Some(Shows::Film(f)) = live.shows.take() {
            // In the fade over the seam both ends are seen. It goes on with the beginning.
            if let Some(s) = f.seam().filter(|s| f.b.is_some() && self.pace.t > *s) { (self.pace.t, self.mixed) = (self.pace.t - s, true); }
            f.end();
            live.chip.no_film();
        }
        (live.next, live.before) = (None, None);
        live.chip.settle();
        sheet::trim();
        #[cfg(test)]
        GIVEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(f64::MAX)
    }

    /// The picture of a film that is due.
    fn play(&mut self, now: f64, runs: bool) -> Result<f64> {
        let Some(Live { chip, shows: Some(Shows::Film(f)), before, .. }) = &mut self.live else { return Ok(f64::MAX) };
        // The time of the film stands still while the decoder is behind, and after a sleep of the PC.
        let gap = (now - self.last).min(self.plan + 0.1);
        self.last = now;
        let behind = f.a.next().is_none() && !f.a.over();
        if runs && !behind { self.pace.step(gap, 0.0); }
        let (t, seam) = (self.pace.t, f.seam());
        let (mut new, mut bad) = (before.is_some(), None);
        for (r, t) in [(Some(&mut f.a), t), (f.b.as_mut().filter(|_| seam.is_some_and(|s| t >= s)), t - seam.unwrap_or(0.0))] {
            match r.map(|r| r.go(chip, t + 0.0005)).transpose()? {
                Some(Seen::New) => new = true,
                Some(Seen::Broken(e)) => bad = Some(e),
                _ => {}
            }
        }
        if let Some(e) = bad { self.broken(&e, now); return Ok(0.0); }
        #[cfg(test)]
        if new { lock(&SHOWN).push((f.a.at, Instant::now())); }
        let mut wait = match f.a.next() { Some(at) => at - t, None if f.a.over() => f64::MAX, None => 0.002 };
        if let (Some(s), Some(l)) = (seam, f.a.info.length) {
            if t >= s && f.b.is_some() { (new, wait) = (true, 0.0); }
            if t >= l {
                // Its beginning stands there alone now. Not there yet: the last picture waits for it.
                match f.b.take() { Some(b) => { (f.a, f.asked) = (b, false); self.pace.t = t - s; self.tidy = now + TIDY; } None => { self.pace.t = l; wait = 0.005; } }
            } else if t > l - LEAD && !f.asked {
                f.asked = true;
                if let Some(face) = self.face.clone() {
                    let lab = f.a.lab.clone();
                    let (me, path) = (self.me.clone(), match &face.art { Art::Film(p) | Art::Picture(p) => p.clone(), Art::Scene(_) => PathBuf::new() });
                    let _ = std::thread::Builder::new().name("wallpaper-reads".into()).spawn(move || { let _ = me.send(Msg::Ready(Ready::Seam(face, guard(|| Reel::open(&path, 0.0, true, lab).map(Box::new)).unwrap_or_else(|| Err("it stopped".into()))))); });
                }
            }
            wait = wait.min(if t < l - LEAD { l - LEAD - t } else if t < s { s - t } else { f64::MAX });
        }
        // While something fades or gets slower each picture of the screen counts, but sixty a second are enough.
        let speed = self.pace.speed();
        let wait = if before.is_some() || speed < 1.0 { 1.0 / 60.0 } else { wait.max(if seam.is_some_and(|s| self.pace.t >= s) { 1.0 / 60.0 } else { 0.0 }) };
        if new {
            #[cfg(test)]
            self.draw(now)?;
            self.tell_moment();
        }
        if now >= self.tidy {
            self.tidy = f64::MAX;
            if let Some(Live { shows: Some(Shows::Film(f)), .. }) = &self.live { if let Some(l) = &f.a.lab { l.tidy(); } }
            sheet::trim();
        }
        self.plan = (wait - (self.now() - now)).max(0.0);
        Ok(self.plan)
    }
    /// The film cannot go on. Perhaps there is another one in its place: once it is opened anew.
    fn broken(&mut self, why: &str, now: f64) {
        log(&format!("the film of the wallpaper broke off: {why}"));
        if let Some(l) = &mut self.live { l.shows = None; }
        let twice = self.broke.replace(now).is_some_and(|b| now - b < 10.0);
        match self.face.clone() { Some(f) if twice => self.refuse(f, why), _ => self.stale = true }
    }

    /// Shown for the first time, or again: see-through until it is drawn, then it comes up over the picture of Windows.
    fn rise(&mut self) {
        if let Some(l) = &mut self.live { l.before = None; }
        for _ in 0..2 { // the second time its colours, when the scene fails
            let Err(e) = self.on_screen() else { break };
            self.lost(&format!("the scene does not come on the screen: {e}"));
        }
        self.risen = true;
        let from = Instant::now();
        loop {
            let k = from.elapsed().as_secs_f64() / RISE;
            self.sheet.alpha((soft(k) * 255.0) as u8);
            if k >= 1.0 { break; }
            std::thread::sleep(Duration::from_millis(16));
        }
    }

    /// With another chip, from the second that is seen.
    fn anew(&mut self) {
        let before = self.live.take();
        aside(self.sheet, &mut self.old, before);
        self.stale = true;
    }
    fn later(&mut self) {
        let now = self.now();
        self.fails = if now - self.built > 60.0 { 1 } else { self.fails + 1 };
        self.again = now + f64::from(1 << self.fails.min(8));
    }

    /// The chip or the scene failed. The colours of the scene stand there until it works again.
    fn lost(&mut self, why: &str) {
        log(why);
        self.later();
        if self.live.as_ref().is_some_and(|l| !l.chip.weak) { self.anew(); }
        let Some(face) = self.wanted() else { return };
        let Art::Scene(id) = &face.art else {
            if self.face.as_ref() == Some(&face) { self.kept = Some((face, self.pace.t)); }
            return self.face = None;
        };
        if self.flat && self.face.as_ref() == Some(&face) && self.live.is_some() && !self.bare() { return; }
        let ((w, h), v) = (self.sheet.size(), face.v);
        let p = scenes::find(id).gradient(face.dark, STILL, (STILL * h / w).max(1));
        self.fit = (w, h);
        if let Err(e) = self.lay(&p, face, true) {
            log(&format!("nothing can be drawn here: {e}"));
            self.leave();
            self.face = None; // the picture of Windows is better than nothing: wallpaper.rs sees it, and begins anew after a while
            return;
        }
        self.hand_on(&p, v);
    }

    /// A small picture for everybody who needs the wallpaper as one: the glass, the colours, Windows itself. In the colours of the scene, not
    /// of the screen.
    fn still(&mut self) -> Result<()> {
        let (v, Some(Live { chip, shows: Some(Shows::Scene(view)), .. })) = (self.face.as_ref().map_or(0, |f| f.v), &mut self.live) else { return Ok(()) };
        let (w, h) = view.full;
        if let Some(p) = sheet::from_bgra(&view.picture(chip, self.pace.t, self.pace.hour)?, w, h) { self.hand_on(&p, v); }
        Ok(())
    }
    fn hand_on(&mut self, p: &RgbImage, v: u64) {
        self.flow.sent(self.now());
        let small = image::imageops::thumbnail(p, STILL, (STILL * p.height() / p.width().max(1)).max(1));
        if let Some(j) = sheet::jpeg(&small, 92) { (self.hear)(Heard::Still(v, j)); }
    }

    fn leave(&mut self) { for l in [self.live.take(), self.old.take()].into_iter().flatten() { go(self.sheet, l); } }
}

/// Everything of it, and its child.
fn go(sheet: Sheet, mut l: Live) { if let Some((s, child)) = l.screen.take() { drop(s); sheet.drop_child(child); } }
/// Its picture stays on the screen for now. Only one waits like that: the one that has a picture.
fn aside(sheet: Sheet, old: &mut Option<Live>, l: Option<Live>) {
    let Some(mut l) = l else { return };
    (l.shows, l.next, l.before) = (None, None, None);
    let gone = if l.screen.is_some() { old.replace(l) } else { Some(l) };
    if let Some(l) = gone { go(sheet, l); }
}
