//! A Mac title strip for apps that draw their own title bar. The lights on it come from `lights`; here is where it stands,
//! what is changed on the app for it, and how that is taken back.
//! The strip lies behind the app and reaches a little under it, so that the round corners of the app show its colour. A
//! window that leaves no room above itself is moved down. A maximised one becomes what a zoomed window is on the Mac: a
//! large one, as large as the screen leaves room below the strip. Programs do not let a maximised window be moved.
//! Every window that was changed carries a mark (a window property), so any process can find it and put it back.
use crate::lights::{dwm, rect_of, sized, style};
use crate::{frames, lights, small_places, sys, windows_list, Rect};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HWND, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_VISIBLE_FRAME_BORDER_THICKNESS,
};
use windows::Win32::UI::WindowsAndMessaging::*;

// ---------------------------------------------------------------- the rules, without Windows

/// Game engines. Some of them have a frame, and nobody wants a strip above a game.
const GAMES: [&str; 6] = ["UnityWndClass", "UnrealWindow", "SDL_app", "GLFW30", "Valve001", "CryENGINE"];

fn css(n: f32, scale: f32) -> i32 {
    (n * scale).round() as i32
}

/// Height of the strip above the app.
pub(crate) fn height(scale: f32) -> i32 {
    css(28.0, scale)
}

#[derive(Debug, Clone, Copy)]
struct Facts<'a> {
    /// A window of another program with a frame: no tool window, no remote desktop, nothing that runs as administrator.
    dressable: bool,
    /// It has no title bar of Windows.
    own_bar: bool,
    full_screen: bool,
    ex: u32,
    class: &'a str,
    /// It says where its buttons are, so they are certain.
    tells: bool,
    wide: i32,
    scale: f32,
}

fn gets_strip(f: &Facts) -> bool {
    f.dressable
        && f.own_bar
        && !f.full_screen
        && f.ex & (WS_EX_TOOLWINDOW.0 | WS_EX_LAYOUTRTL.0) == 0
        && !GAMES.contains(&f.class)
        && f.wide >= css(if f.tells { 120.0 } else { 200.0 }, f.scale)
}

fn near_by(a: Rect, b: Rect, far: i32) -> bool {
    let close = |a: i32, b: i32| (a - b).abs() <= far;
    close(a.x, b.x) && close(a.y, b.y) && close(a.x + a.w, b.x + b.w) && close(a.y + a.h, b.y + b.h)
}

/// The same place, but for what rounding does to a program that knows nothing of the scale of the screen.
fn near(a: Rect, b: Rect) -> bool {
    near_by(a, b, 2)
}

/// What is written on a window: where we put it, by how much it was moved down, and how much lower it was made. `by` is 0
/// while it stands where it stood.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Mark { at: Rect, by: i32, cut: i32 }
impl Mark {
    fn pack(self) -> u64 {
        1 | (self.by as u16 as u64) << 16 | (self.cut as u16 as u64) << 32
    }
    fn unpack(v: u64, at: Option<Rect>) -> Option<Mark> {
        let part = |at: u32| (v >> at) as u16 as i32;
        at.filter(|_| v & 1 == 1).map(|at| Mark { at, by: part(16), cut: part(32) })
    }
    fn unmoved(at: Rect) -> Mark {
        Mark { at, by: 0, cut: 0 }
    }
    /// The window is still where we put it. Moved or sized by anybody since then, it stands where it should.
    fn holds(&self, window: Rect) -> bool {
        self.by > 0 && near(self.at, window)
    }
    /// Where the window would be without us.
    fn home(&self, window: Rect) -> Rect {
        if self.holds(window) { Rect { y: window.y - self.by, h: window.h + self.cut, ..window } } else { window }
    }
}

/// A place in one number. No window has the number 0: it would have no width.
fn pack_place(r: Rect) -> u64 {
    let near = |n: i32| n.clamp(i16::MIN as i32, i16::MAX as i32) as u16 as u64;
    let size = |n: i32| n.clamp(1, u16::MAX as i32) as u64;
    near(r.x) | near(r.y) << 16 | size(r.w) << 32 | size(r.h) << 48
}
fn unpack_place(v: u64) -> Option<Rect> {
    let part = |at: u32| (v >> at) as u16;
    (v != 0).then_some(Rect { x: part(0) as i16 as i32, y: part(16) as i16 as i32, w: part(32) as i32, h: part(48) as i32 })
}

/// A window that is large by us: what it was asked to be, whether that came, and how often it was asked in vain.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Large { put: Rect, settled: bool, tries: u32 }
impl Large {
    const MOST: u32 = 3;
    pub(crate) fn ask(before: Option<Large>, to: Rect) -> Large {
        // Its edge is only guessed at first, so the second wish may be another one than the first.
        Large { put: to, settled: false, tries: before.filter(Large::asked).map_or(0, |l| l.tries) + 1 }
    }
    /// It was told to become large and is not yet.
    pub(crate) fn asked(&self) -> bool {
        !self.settled
    }
    pub(crate) fn came(self) -> Large {
        Large { settled: true, tries: 0, ..self }
    }
    pub(crate) fn stands(&self, window: Rect) -> bool {
        near(self.put, window)
    }
}

/// A window and what is around it, in pixels of the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Scene {
    pub(crate) window: Rect,
    /// What can be seen of it, without the invisible edge for resizing.
    seen: Rect,
    work: Rect,
    /// Maximised by Windows.
    zoomed: bool,
    resizable: bool,
    /// It follows the pointer at this moment, so nobody may correct it.
    steered: bool,
    scale: f32,
    /// How thick the line around the window is.
    line: i32,
    mark: Option<Mark>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Plan {
    /// The strip, with the part that lies behind the app.
    Stay { strip: Rect },
    /// The app has to make room. `by` and `cut` are for the mark.
    Move { to: Rect, by: i32, cut: i32 },
    /// It is maximised, or large with the wrong size: it becomes as large as there is room.
    Enlarge(Rect),
    /// The program maximised a window that was large already: back to its earlier place, as on the Mac.
    Home,
    /// Somebody else has moved a large window: it is an ordinary one again.
    Ended,
    /// It does not take the size: it stays maximised, and gets no strip as long as it is.
    Refused,
    Wait,
}

/// The invisible edge of a window: left, top, right, below.
fn edges(s: &Scene) -> (i32, i32, i32, i32) {
    if s.zoomed {
        // Its edge hangs over the screen now. As a normal window it has the same edge, invisible but for the line.
        let edge = ((s.work.x - s.window.x).clamp(0, css(16.0, s.scale)) - s.line).max(0);
        (edge, 0, edge, edge)
    } else {
        let (w, v) = (s.window, s.seen);
        (v.x - w.x, v.y - w.y, w.x + w.w - v.x - v.w, w.y + w.h - v.y - v.h)
    }
}

/// Where a window has to be so that what is seen of it fills the room below the strip.
pub(crate) fn large_place(s: &Scene) -> Rect {
    let (high, (left, top, right, below)) = (height(s.scale), edges(s));
    Rect { x: s.work.x - left, y: s.work.y + high - top, w: s.work.w + left + right, h: s.work.h - high + top + below }
}

/// Three quarters of the room, in its middle: for a large window whose earlier place nobody knows.
fn three_quarters(s: &Scene) -> Rect {
    let (high, (left, top, right, below)) = (height(s.scale), edges(s));
    let (w, h) = (s.work.w * 3 / 4, s.work.h * 3 / 4);
    let (x, y) = (s.work.x + (s.work.w - w) / 2, s.work.y + high + ((s.work.h - high - h) / 2).max(0));
    Rect { x: x - left, y: y - top, w: w + left + right, h: h + top + below }
}

pub(crate) fn plan(s: &Scene, large: Option<Large>) -> Plan {
    let high = height(s.scale);
    let stay = Plan::Stay { strip: Rect { x: s.seen.x, y: s.seen.y - high, w: s.seen.w, h: high + css(12.0, s.scale) } };
    if s.steered {
        return if s.zoomed { Plan::Wait } else { stay };
    }
    let to = large_place(s);
    let vain = |l: Large| l.asked() && l.tries >= Large::MOST;
    match large {
        Some(l) if s.zoomed && l.settled => return Plan::Home,
        Some(_) if !s.zoomed && near(s.window, to) => return stay,
        Some(l) if vain(l) => return Plan::Refused,
        Some(l) if !s.zoomed && l.settled && near(l.put, to) => return Plan::Ended,
        None if !s.zoomed => {}
        _ => return Plan::Enlarge(to),
    }
    if s.seen.y - high >= s.work.y {
        return stay;
    }
    let y = s.window.y.max(s.work.y - (s.seen.y - s.window.y)) + high;
    // A window as high as the screen gives up its upper edge instead of losing its lower one behind the taskbar.
    let (bottom, end) = (s.seen.y + s.seen.h, s.work.y + s.work.h);
    let out = bottom + y - s.window.y - end;
    let cut = if s.resizable && bottom <= end && out > 0 && s.window.h - out >= css(120.0, s.scale) { out } else { 0 };
    let to = Rect { y, h: s.window.h - cut, ..s.window };
    let home = s.mark.map_or(s.window, |m| m.home(s.window));
    Plan::Move { to, by: to.y - home.y, cut: home.h - to.h }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Turn {
    Now,
    /// The last one may not have arrived yet.
    Soon,
    /// The program puts itself back each time: it is left alone from now on.
    Lost,
}

/// How often one window was corrected. Two programs must never move it to and fro, neither fast nor slowly.
#[derive(Default)]
pub(crate) struct Fight { times: Vec<Instant>, last: Option<Instant>, lost: bool, retried: u32 }
impl Fight {
    const RETRIES: u32 = 3;
    const FAST: (usize, Duration) = (5, Duration::from_secs(3));
    const SLOW: (usize, Duration) = (6, Duration::from_secs(60));
    const GAP: Duration = Duration::from_millis(300);
    pub(crate) fn lost(&self) -> bool {
        self.lost
    }
    pub(crate) fn give_up(&mut self) {
        self.lost = true;
    }
    /// The user has moved the window himself, and what follows from that is no doing of the program. One that was given up is
    /// tried again, but not for ever: if it fights on, each try can be seen.
    pub(crate) fn by_hand(&mut self) {
        self.times.clear();
        if self.lost && self.retried < Fight::RETRIES {
            (self.lost, self.retried) = (false, self.retried + 1);
        }
    }
    /// Another step of the correction that was counted already.
    pub(crate) fn again(&mut self, now: Instant) -> Turn {
        if self.lost {
            return Turn::Lost;
        }
        if self.last.is_some_and(|t| now.duration_since(t) < Fight::GAP) {
            return Turn::Soon;
        }
        self.last = Some(now);
        Turn::Now
    }
    pub(crate) fn go(&mut self, now: Instant) -> Turn {
        let turn = self.again(now);
        if turn != Turn::Now {
            return turn;
        }
        self.times.retain(|t| now.duration_since(*t) < Fight::SLOW.1);
        let within = |span: Duration| self.times.iter().filter(|t| now.duration_since(**t) < span).count();
        if [Fight::FAST, Fight::SLOW].into_iter().any(|(most, span)| within(span) >= most) {
            self.lost = true;
            return Turn::Lost;
        }
        self.times.push(now);
        Turn::Now
    }
}

const NONE: u32 = 0xffff_fffe; // DWMWA_COLOR_NONE
const DEFAULT: u32 = 0xffff_ffff; // DWMWA_COLOR_DEFAULT

/// The line around a window that has no strip any more. `framed`: `frames` colours it, dark or light, as in Dress there.
const fn edge_back(framed: Option<bool>) -> u32 {
    match framed {
        Some(true) => 0x52_4a4a,
        Some(false) => 0xc4_bebe,
        None => DEFAULT,
    }
}

// ---------------------------------------------------------------- buttons that are only seen, without Windows

/// So many pixels at the upper edge of a program are covered: Chromium draws a line in the accent colour of Windows there.
pub(crate) const LINE: i32 = 2;

/// Minimise, maximise and close, as found in a picture of the upper right corner of a window: how far they reach from its
/// right edge, where their row begins, how high it is, and the colour they stand on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Signs { pub(crate) wide: i32, pub(crate) top: i32, pub(crate) high: i32, pub(crate) ground: [u8; 3] }

/// Something drawn on the ground: its first and last pixels, and how many it has.
#[derive(Clone, Copy)]
struct Blot { l: i32, t: i32, r: i32, b: i32, n: i32 }
impl Blot {
    fn w(&self) -> f32 {
        (self.r - self.l + 1) as f32
    }
    fn h(&self) -> f32 {
        (self.b - self.t + 1) as f32
    }
    fn middle(&self) -> (f32, f32) {
        ((self.l + self.r + 1) as f32 / 2.0, (self.t + self.b + 1) as f32 / 2.0)
    }
    fn with(&self, o: &Blot) -> Blot {
        Blot { l: self.l.min(o.l), t: self.t.min(o.t), r: self.r.max(o.r), b: self.b.max(o.b), n: self.n + o.n }
    }
    fn touches(&self, o: &Blot, gap: i32) -> bool {
        self.l - gap <= o.r && o.l - gap <= self.r && self.t - gap <= o.b && o.t - gap <= self.b
    }
}

/// All that hangs together, no larger than `most`. What is larger is no sign, and what is near together is one.
fn blots(ink: &[bool], w: i32, h: i32, most: i32, gap: i32) -> Option<Vec<Blot>> {
    let (mut left, mut found, mut todo) = (ink.to_vec(), Vec::<Blot>::new(), Vec::new());
    for start in 0..w * h {
        if !std::mem::take(&mut left[start as usize]) {
            continue;
        }
        let (x, y) = (start % w, start / w);
        let mut blot = Blot { l: x, t: y, r: x, b: y, n: 0 };
        todo.push((x, y));
        while let Some((x, y)) = todo.pop() {
            blot = blot.with(&Blot { l: x, t: y, r: x, b: y, n: 1 });
            for (x, y) in (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (x + dx, y + dy))) {
                if (0..w).contains(&x) && (0..h).contains(&y) && std::mem::take(&mut left[(y * w + x) as usize]) {
                    todo.push((x, y));
                }
            }
        }
        if blot.w() <= most as f32 && blot.h() <= most as f32 {
            found.push(blot);
        }
        if found.len() > 200 {
            return None; // a picture, not a title bar
        }
    }
    let mut i = 0;
    while i < found.len() {
        match (i + 1..found.len()).find(|&k| found[i].touches(&found[k], gap)) {
            Some(k) => {
                let other = found.swap_remove(k);
                found[i] = found[i].with(&other);
                i = 0; // it may touch one of the earlier ones now
            }
            None => i += 1,
        }
    }
    Some(found)
}

/// The even piece inside a sign: all that can be reached from its middle without crossing a line. None: a line is there, or a
/// way out.
fn inside(ink: &[bool], w: i32, b: &Blot) -> Option<Blot> {
    // A little to the left and down: there the middle of the front one of two frames is.
    let start = (b.l + (0.42 * b.w()) as i32, b.t + (0.58 * b.h()) as i32);
    let (mut been, mut todo) = (std::collections::HashSet::new(), vec![start]);
    let mut hole = Blot { l: start.0, t: start.1, r: start.0, b: start.1, n: 0 };
    while let Some((x, y)) = todo.pop() {
        if ink[(y * w + x) as usize] || !been.insert((x, y)) {
            continue;
        }
        if x <= b.l || x >= b.r || y <= b.t || y >= b.b {
            return None;
        }
        hole = hole.with(&Blot { l: x, t: y, r: x, b: y, n: 1 });
        todo.extend([(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)]);
    }
    (hole.n > 0).then_some(hole)
}

/// The sign for maximise: four drawn sides and nothing between them. Or that of a maximised window: the same, and a second
/// one looks out behind it, above and at the right.
fn is_frame(ink: &[bool], w: i32, b: &Blot, scale: f32) -> bool {
    let Some(hole) = inside(ink, w, b) else { return false };
    let on = |x: i32, y: i32| ink[(y * w + x) as usize];
    let near = |a: i32, b: i32| (a - b).abs() as f32 <= (0.8 * scale).max(1.0);
    let (left, above, right, below) = (hole.l - b.l, hole.t - b.t, b.r - hole.r, b.b - hole.b);
    // Its sides are straight: a round one leaves more of its corners empty.
    let missing = hole.w() * hole.h() - hole.n as f32;
    let straight = missing <= (0.12 * hole.w() * hole.h()).max(4.0) && hole.w() >= 0.45 * b.w() && hole.h() >= 0.45 * b.h();
    if !straight || !near(left, below) || left.max(below) as f32 > 2.5 * scale + 1.0 {
        return false;
    }
    if near(left, right) && near(above, below) {
        // The outermost pixels may be so faint that only a part of them counts, so the next ones count too.
        let across = |y: i32, next: i32| (b.l..=b.r).filter(|x| on(*x, y) || on(*x, next)).count() as f32 >= 0.7 * b.w();
        let down = |x: i32, next: i32| (b.t..=b.b).filter(|y| on(x, *y) || on(next, *y)).count() as f32 >= 0.7 * b.h();
        return across(b.t, b.t + 1) && across(b.b, b.b - 1) && down(b.l, b.l + 1) && down(b.r, b.r - 1);
    }
    let out = right - left;
    let (middle, round) = ((b.l + b.r) / 2, (0.15 * b.w()) as i32 + 1);
    out as f32 >= 0.8 * scale
        && near(right, above)
        && right as f32 <= 0.42 * b.w()
        && !on(b.l, b.t)
        && !on(b.r, b.b)
        && (middle..=b.r - round).all(|x| (b.t..=b.t + left).any(|y| on(x, y)))
        && (b.t + round..=(b.t + b.b) / 2).all(|y| (b.r - left..=b.r).any(|x| on(x, y)))
}

/// The three buttons in the upper right corner, or None when it is not sure that it is them. `rgba`: `w` x `h` pixels.
pub(crate) fn signs(rgba: &[u8], w: i32, h: i32, scale: f32) -> Option<Signs> {
    if w <= 0 || h <= 0 || rgba.len() != w as usize * h as usize * 4 {
        return None;
    }
    let mut count: HashMap<[u8; 3], i32> = HashMap::new();
    for c in rgba.as_chunks::<4>().0 {
        *count.entry([c[0], c[1], c[2]]).or_default() += 1;
    }
    // An even ground is one colour over and over. Below the title bar there may be another one.
    let mut grounds: Vec<_> = count.into_iter().filter(|(_, n)| n * 12 >= w * h).collect();
    grounds.sort_by_key(|(c, n)| (-n, *c));
    grounds.into_iter().find_map(|(ground, _)| signs_on(ground, rgba, w, h, scale))
}

fn signs_on(ground: [u8; 3], rgba: &[u8], w: i32, h: i32, scale: f32) -> Option<Signs> {
    let corner = css(8.0, scale);
    // The line of the program, the line around the window, and what is seen of the strip beside the round corner.
    let aside = |x: i32, y: i32| y < LINE || x >= w - LINE || (y < corner && x >= w - corner);
    let off = |x: i32, y: i32| {
        let at = (y * w + x) as usize * 4;
        if aside(x, y) { 0 } else { (0..3).map(|k| rgba[at + k].abs_diff(ground[k])).max().unwrap_or(0) }
    };
    let ink: Vec<bool> = (0..w * h).map(|i| off(i % w, i / w) > 24).collect();
    let all = blots(&ink, w, h, css(22.0, scale), css(2.0, scale).max(1))?;
    let inked = |x: f32, y: f32, around: f32| {
        let (from, to) = (|n: f32| (n - around).floor() as i32, |n: f32| (n + around).floor() as i32);
        (from(y)..=to(y)).any(|y| (from(x)..=to(x)).any(|x| (0..w).contains(&x) && (0..h).contains(&y) && ink[(y * w + x) as usize]))
    };
    let sized = |n: f32| (6.0 * scale - 1.0..=20.0 * scale).contains(&n);
    let square = |b: &Blot| sized(b.w()) && sized(b.h()) && (0.72..=1.38).contains(&(b.w() / b.h()));
    // Both diagonals are drawn, and the middle of each side is free: no plus, no frame, no disc.
    let is_x = |b: &Blot| {
        let at = |x: f32, y: f32| (b.l as f32 + x * b.w(), b.t as f32 + y * b.h());
        let drawn = |i: i32| {
            let t = 0.06 + 0.88 * i as f32 / 8.0;
            [at(t, t), at(t, 1.0 - t)].into_iter().all(|(x, y)| inked(x, y, 0.08 * b.w()))
        };
        let free = [(0.5, 0.08), (0.5, 0.92), (0.08, 0.5), (0.92, 0.5)].into_iter().all(|(x, y)| {
            let (x, y) = at(x, y);
            !inked(x, y, 0.0)
        });
        square(b) && (0..=8).all(drawn) && free
    };
    let is_dash = |b: &Blot| sized(b.w()) && b.h() <= (3.5 * scale).max(2.0) && b.w() >= 3.0 * b.h() && b.n as f32 >= 0.6 * b.w() * b.h();
    for close in all.iter().filter(|b| w as f32 - b.middle().0 <= 40.0 * scale && is_x(b)) {
        let (cx, cy) = close.middle();
        for large in all.iter().filter(|b| square(b) && (b.middle().1 - cy).abs() <= 2.0 * scale && is_frame(&ink, w, b, scale)) {
            let each = cx - large.middle().0;
            let same = |b: &&Blot| (large.middle().0 - b.middle().0 - each).abs() <= (1.5 * scale).max(1.5) && (b.middle().1 - cy).abs() <= 6.0 * scale;
            let Some(dash) = all.iter().filter(|b| is_dash(b)).find(same).filter(|_| (24.0 * scale - 1.0..=50.0 * scale + 1.0).contains(&each)) else { continue };
            // Nothing else may stand in what would be covered.
            let three = [dash, large, close];
            let left = (dash.middle().0 - each / 2.0).floor() as i32;
            let sign = |x: i32, y: i32| three.iter().any(|b| (b.l - 2..=b.r + 2).contains(&x) && (b.t - 2..=b.b + 2).contains(&y));
            let even = |y: i32| (left..w).all(|x| off(x, y) <= 8 || sign(x, y));
            let middle = cy as i32;
            if left < 0 || !even(middle) {
                continue;
            }
            let (mut top, mut end) = (middle, middle + 1);
            while top > 0 && even(top - 1) {
                top -= 1;
            }
            // As far below the signs as it goes above them.
            let last = ((2.0 * cy).round() as i32 - top).min(h);
            while end < last && even(end) {
                end += 1;
            }
            let whole = three.iter().all(|b| b.t - 2 >= top && b.b + 2 < end);
            if whole && end - top >= css(14.0, scale) {
                return Some(Signs { wide: w - left, top, high: end - top, ground });
            }
        }
    }
    None
}

/// The search for buttons that do not answer. Two pictures one after the other have to say the same, and once found they are
/// looked for again only when the window has another size or colour: they are covered then, and cannot be seen.
#[derive(Default)]
pub(crate) struct Sight { about: Option<((i32, i32), [u8; 3])>, last: Option<Signs>, sure: bool, tries: u32 }
impl Sight {
    const MOST: u32 = 10;
    /// True when the window has another size or colour than before: all begins anew.
    pub(crate) fn about(&mut self, size: (i32, i32), colour: [u8; 3]) -> bool {
        let same = self.about.is_some_and(|(s, c)| s == size && c.iter().zip(colour).all(|(a, b)| a.abs_diff(b) <= 8));
        if !same {
            *self = Sight { about: Some((size, colour)), ..Default::default() };
        }
        !same
    }
    pub(crate) fn known(&self) -> Option<Signs> {
        self.last.filter(|_| self.sure)
    }
    pub(crate) fn rests(&self) -> bool {
        self.sure || self.tries >= Sight::MOST
    }
    /// It came to the front: worth a few more looks.
    pub(crate) fn anew(&mut self) {
        self.tries = 0;
    }
    /// What the picture shows. True: look once more, soon.
    pub(crate) fn saw(&mut self, found: Option<Signs>) -> bool {
        self.tries += 1;
        self.sure = found.is_some() && found == self.last;
        self.last = found;
        found.is_some() && !self.sure
    }
}

// ---------------------------------------------------------------- the drawing, without Windows

pub(crate) fn is_dark(c: [u8; 3]) -> bool {
    c[0] as f32 * 0.299 + c[1] as f32 * 0.587 + c[2] as f32 * 0.114 < 140.0
}

/// The piece over the buttons of the app, as premultiplied blue, green, red, alpha. `round`: radius of its upper right corner.
pub(crate) fn patch(w: i32, h: i32, c: [u8; 3], round: f32) -> Vec<u8> {
    let mut out = Vec::with_capacity((w.max(0) * h.max(0) * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (x as f32 + 0.5 - (w as f32 - round), round - y as f32 - 0.5);
            let a = if dx > 0.0 && dy > 0.0 { (0.5 + round - dx.hypot(dy)).clamp(0.0, 1.0) } else { 1.0 };
            out.extend([c[2], c[1], c[0], 255].map(|v| (v as f32 * a).round() as u8));
        }
    }
    out
}

/// The whole patch, `w` x `h`: the line along the upper edge of the program, and the piece over its buttons with its colour.
/// All the rest is empty and lets the mouse through.
pub(crate) fn cover(w: i32, h: i32, line: [u8; 3], buttons: Option<(Rect, [u8; 3])>, round: f32) -> Vec<u8> {
    let row = w.max(0) as usize * 4;
    let mut out = vec![0u8; row * h.max(0) as usize];
    let ends = out.len().min(row * LINE as usize);
    out[..ends].as_chunks_mut::<4>().0.fill([line[2], line[1], line[0], 255]);
    if let Some((r, ground)) = buttons {
        let piece = patch(r.w, r.h, ground, round);
        for y in r.y.max(0)..(r.y + r.h).min(h) {
            for x in r.x.max(0)..(r.x + r.w).min(w) {
                let (to, from) = (y as usize * row + x as usize * 4, ((y - r.y) * r.w + x - r.x) as usize * 4);
                out[to..to + 4].copy_from_slice(&piece[from..from + 4]);
            }
        }
    }
    out
}

/// A fine line where the strip ends, for an app whose upper edge has more than one colour.
pub(crate) fn hairline(picture: &mut [u8], w: i32, bar: i32, scale: f32, dark: bool) {
    let row = w.max(0) as usize * 4;
    let (from, to) = ((bar - css(1.0, scale).max(1)).max(0) as usize * row, bar.max(0) as usize * row);
    let Some(line) = picture.get_mut(from..to) else { return };
    for c in line.as_chunks_mut::<4>().0 {
        let ink = if dark { c[3] as u32 } else { 0 };
        for v in &mut c[..3] {
            *v = ((*v as u32 * 86 + ink * 14) / 100) as u8;
        }
    }
}

// ---------------------------------------------------------------- questions to Windows

const MARK: PCWSTR = w!("MacIntoPcCap");
/// The earlier normal place of a window that we made large, as Windows counts it (rcNormalPosition).
const ZOOM: PCWSTR = w!("MacIntoPcZoom");
/// Where we have put a window, as it is on the screen.
const AT: PCWSTR = w!("MacIntoPcCapAt");

fn read(h: HWND, what: PCWSTR) -> u64 {
    unsafe { GetPropW(h, what) }.0 as usize as u64
}
fn write(h: HWND, what: PCWSTR, v: u64) -> bool {
    unsafe { SetPropW(h, what, Some(HANDLE(std::ptr::without_provenance_mut(v as usize)))) }.is_ok()
}
fn wipe(h: HWND, what: PCWSTR) {
    let _ = unsafe { RemovePropW(h, what) };
}

pub(crate) fn mark_of(h: HWND) -> Option<Mark> {
    Mark::unpack(read(h, MARK), unpack_place(read(h, AT)))
}
fn mark(h: HWND, m: Mark) -> bool {
    write(h, AT, pack_place(m.at)) && write(h, MARK, m.pack())
}

/// This window is large because we made it so: for the user it is a maximised one, though Windows says that it is not.
pub fn zoomed(hwnd: i64) -> bool {
    read(sys::hwnd(hwnd), ZOOM) != 0
}

fn maximised(h: HWND) -> bool {
    unsafe { IsZoomed(h) }.as_bool()
}

fn seen_of(h: HWND, window: Rect) -> Rect {
    dwm::<RECT>(h, DWMWA_EXTENDED_FRAME_BOUNDS).map(sized).filter(|r| r.w > 0 && r.h > 0).unwrap_or(window)
}

/// The whole screen of a window, and the part that bars leave free.
fn screen_of(h: HWND) -> Option<(Rect, Rect)> {
    sys::monitor_rects(sys::monitor_of(h)).map(|(all, work)| (sized(all), sized(work)))
}

/// `trial`: the window was named by hand and may be ours. Call with physical pixels, like all below.
pub(crate) fn may_have(h: HWND, trial: bool, tells: bool, scale: f32) -> bool {
    let Some(window) = rect_of(h) else { return false };
    gets_strip(&Facts {
        dressable: trial || frames::is_dressable(h),
        own_bar: frames::title_bar(h).is_none(),
        full_screen: frames::fills_screen(h),
        ex: unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32,
        class: &sys::class_name(h),
        tells,
        wide: seen_of(h, window).w,
        scale,
    })
}

/// None: the window is gone, or moves so fast that no two answers fit together.
pub(crate) fn scene(h: HWND, scale: f32, steered: bool) -> Option<Scene> {
    let (_, work) = screen_of(h)?;
    let line = dwm::<u32>(h, DWMWA_VISIBLE_FRAME_BORDER_THICKNESS).filter(|t| (1..=8).contains(t)).map_or(css(1.0, scale), |t| t as i32);
    for _ in 0..3 {
        let window = rect_of(h)?;
        let seen = seen_of(h, window);
        if rect_of(h) == Some(window) {
            let resizable = style(h) & WS_THICKFRAME.0 != 0;
            return Some(Scene { window, seen, work, zoomed: maximised(h), resizable, steered, scale, line, mark: mark_of(h) });
        }
    }
    None
}

// ---------------------------------------------------------------- putting on and taking off

/// All corrections of this process, for trials.
static CORRECTIONS: AtomicU32 = AtomicU32::new(0);

/// Posted to the thread of the window: a program that hangs does not hold us.
fn put(h: HWND, to: Rect) -> bool {
    let how = SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
    unsafe { SetWindowPos(h, None, to.x, to.y, to.w, to.h, how) }.is_ok()
}

/// The windows from the front to the back as they were before some of them are changed, and which these are. Windows puts each
/// one that is maximised to the front, and every program does it in its own time: what lies above a window meanwhile says
/// nothing. `walls`: windows with more rights, behind which nobody lets us go. They do not count then.
struct Order { all: Vec<HWND>, moved: Vec<HWND>, walls: RefCell<Vec<HWND>> }
impl Order {
    fn now() -> Order {
        Order { all: shown(), moved: Vec::new(), walls: RefCell::default() }
    }
    fn rank(&self, h: HWND) -> Option<usize> {
        self.all.iter().position(|w| *w == h)
    }
    /// The next one above it that is still there. None: it was the first of its kind.
    fn above(&self, h: HWND) -> Option<HWND> {
        let next = self.all[..self.rank(h)?].iter().rev().copied().find(|w| unsafe { IsWindowVisible(*w) }.as_bool() && !self.walls.borrow().contains(w))?;
        (lights::topmost(next) == lights::topmost(h)).then_some(next)
    }
    /// Behind the one that was above it, or the next above that when we may not go there.
    fn send_back(&self, h: HWND) {
        let above_us = |w: HWND| frames::above_us(sys::window_ids(w).0);
        while let Some(above) = self.above(h) {
            if go_behind(h, above) || !above_us(above) || above_us(h) {
                return;
            }
            self.walls.borrow_mut().push(above);
        }
    }
    /// Sends back those of the changed ones that are above a window now which was above them. Never up, and no others. True:
    /// there are none.
    fn again(&self) -> bool {
        let now: Vec<usize> = shown().into_iter().filter(|w| !self.walls.borrow().contains(w)).filter_map(|w| self.rank(w)).collect();
        let mut moved: Vec<usize> = self.moved.iter().filter_map(|&w| self.rank(w)).collect();
        moved.sort_unstable();
        let mut right = true;
        for rank in moved {
            if now.iter().skip_while(|r| **r != rank).any(|r| *r < rank) {
                right = false;
                self.send_back(self.all[rank]);
            }
        }
        right
    }
}

/// All windows that are shown, also those on other virtual desktops, without ours.
fn shown() -> Vec<HWND> {
    windows_list::top_level().into_iter().filter(|&w| unsafe { IsWindowVisible(w) }.as_bool() && !lights::is_overlay(w)).collect()
}

fn go_behind(h: HWND, above: HWND) -> bool {
    let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS;
    unsafe { SetWindowPos(h, Some(above), 0, 0, 0, 0, how) }.is_ok()
}

/// A command with this normal place, as Windows counts it. Posted too.
fn tell(h: HWND, show: u32, more: WINDOWPLACEMENT_FLAGS, normal: Rect) -> bool {
    let p = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        flags: WPF_ASYNCWINDOWPLACEMENT | more,
        showCmd: show,
        rcNormalPosition: RECT { left: normal.x, top: normal.y, right: normal.x + normal.w, bottom: normal.y + normal.h },
        ..Default::default()
    };
    unsafe { SetWindowPlacement(h, &p) }.is_ok()
}

/// Another state with this normal place. Its place in the order of the windows stays.
fn place(h: HWND, show: SHOW_WINDOW_CMD, more: WINDOWPLACEMENT_FLAGS, normal: Rect, order: &mut Order) -> bool {
    // Told to become maximised once more, a window of Explorer goes to its normal place and stays maximised there. And one of a
    // busy program is only maximised still: what we told it before is waiting. From its normal place both get it right.
    if show == SW_SHOWMAXIMIZED && maximised(h) {
        tell(h, SW_SHOWNOACTIVATE.0 as u32, Default::default(), normal);
    }
    let done = tell(h, show.0 as u32, more, normal);
    if done && show != SW_HIDE && show != SW_SHOWMINNOACTIVE {
        order.moved.push(h);
        order.send_back(h); // its program does this right after it, also one that hangs now
    }
    done
}

/// How far the normal place, as Windows counts it, is from that on the screen: bars at the left and at the top do not count.
fn beside_bars(h: HWND) -> (i32, i32) {
    screen_of(h).map_or((0, 0), |(all, work)| (work.x - all.x, work.y - all.y))
}
fn counted_by_windows(h: HWND, r: Rect) -> Rect {
    let (x, y) = beside_bars(h);
    Rect { x: r.x - x, y: r.y - y, ..r }
}

/// The normal place of a window, on the screen, and whether it is maximised again when it is opened.
fn placement(h: HWND) -> Option<(Rect, WINDOWPLACEMENT_FLAGS)> {
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe { GetWindowPlacement(h, &mut p) }.ok()?;
    let (r, (x, y)) = (sized(p.rcNormalPosition), beside_bars(h));
    (r.w > 0 && r.h > 0).then_some((Rect { x: r.x + x, y: r.y + y, ..r }, p.flags & WPF_RESTORETOMAXIMIZED))
}

/// The normal place of a window as Windows counts it, without the room it may have made for its strip.
fn normal_place(h: HWND) -> Option<Rect> {
    let (r, _) = placement(h)?;
    Some(counted_by_windows(h, mark_of(h).map_or(r, |m| m.home(r))))
}

/// The last normal place of each program and kind of window in this run, as Windows counts it.
static SMALL: LazyLock<Mutex<HashMap<(String, String), Rect>>> = LazyLock::new(Mutex::default);

fn kind_of(h: HWND) -> (String, String) {
    (windows_list::exe_of(sys::window_ids(h).0).to_lowercase(), sys::class_name(h))
}

/// Called while a window has its strip and is not large.
pub(crate) fn remember(h: HWND) {
    if let Some(r) = normal_place(h).filter(|_| read(h, ZOOM) == 0) {
        SMALL.lock().unwrap_or_else(PoisonError::into_inner).insert(kind_of(h), r);
    }
}

/// A window that opens exactly where a large one stands: its program was closed while it was large and took that place for
/// its normal one. So it is large by us, and its earlier place is the last one known, or one in the middle.
pub(crate) fn found_large(h: HWND, s: &Scene) -> Option<Large> {
    let to = large_place(s);
    if s.zoomed || !near_by(s.window, to, 3) {
        return None;
    }
    let known = SMALL.lock().unwrap_or_else(PoisonError::into_inner).get(&kind_of(h)).copied();
    let before = known.filter(|r| !near_by(*r, counted_by_windows(h, to), 8)).unwrap_or_else(|| counted_by_windows(h, three_quarters(s)));
    let done = mark(h, Mark::unmoved(s.window)) && write(h, ZOOM, pack_place(before));
    done.then_some(Large { put: s.window, settled: true, tries: 0 })
}

fn counted(done: bool) -> bool {
    CORRECTIONS.fetch_add(done as u32, Ordering::Relaxed);
    done
}

/// Moves the window out of the way. False when Windows refuses.
pub(crate) fn shift(h: HWND, to: Rect, by: i32, cut: i32) -> bool {
    // First the mark: without it nobody could put the window back after a crash.
    counted(mark(h, Mark { at: to, by, cut }) && put(h, to))
}

/// Makes a maximised window an ordinary large one, or gives a large one the right size. It is not brought to the front.
pub(crate) fn enlarge(h: HWND, to: Rect) -> bool {
    if read(h, ZOOM) == 0 {
        remember(h);
        if !normal_place(h).is_some_and(|r| write(h, ZOOM, pack_place(r))) {
            return false;
        }
    }
    let done = mark(h, Mark::unmoved(to));
    counted(done && if maximised(h) { place(h, SW_SHOWNOACTIVATE, Default::default(), counted_by_windows(h, to), &mut Order::now()) } else { put(h, to) })
}

/// Back to the place it had before it was large.
pub(crate) fn go_home(h: HWND) -> bool {
    let Some(before) = unpack_place(read(h, ZOOM)) else { return true };
    let show = if unsafe { IsIconic(h) }.as_bool() { SW_SHOWMINNOACTIVE } else { SW_SHOWNOACTIVATE };
    let done = place(h, show, Default::default(), before, &mut Order::now());
    forget_large(h);
    done
}

/// For somebody who is about to place this window: it is no large window of ours any more and stands at its earlier place
/// when this returns. False: it was no large one, or its program does not take it. Waits up to 400 ms for a busy program.
pub fn home(hwnd: i64) -> bool {
    let _px = sys::PhysicalPixels::enter();
    let h = sys::hwnd(hwnd);
    let Some(large) = rect_of(h).filter(|_| zoomed(hwnd)) else { return false };
    if !go_home(h) || unsafe { IsIconic(h) }.as_bool() {
        return false;
    }
    let until = Instant::now() + Duration::from_millis(400);
    loop {
        if !maximised(h) && rect_of(h).is_some_and(|r| r != large) {
            return true;
        }
        if Instant::now() > until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// It stays as it is, and is no large window of ours any more.
pub(crate) fn forget_large(h: HWND) {
    wipe(h, ZOOM);
    if let (Some(_), Some(r)) = (mark_of(h), rect_of(h)) {
        mark(h, Mark::unmoved(r));
    }
}

/// A large window is maximised by Windows again, with its earlier normal place. A hidden one is not shown for that, and a
/// minimised one stays down. `always`: also when it is not where we put it.
pub(crate) fn maximise(h: HWND, always: bool) {
    maximise_in(h, always, HERE, &mut Order::now());
}

/// How far a window may be from where we put it and still count as not moved by anybody.
const HERE: i32 = 2;
/// The same after the end of a Mac_into_pc. Its bars are gone then, and some programs fit their window into the free room at once:
/// Chrome takes the invisible border at both sides back into the screen.
const FITTED: i32 = 40;
/// A bar that comes or goes, ours or the taskbar, moves such a window up or down by its height and may take that much of the
/// height of the window. Windows does the same to the place of a minimised one.
const BAR: i32 = 200;

/// The window is where we left it, or what became of that when bars came and went at the end. `by_bars` is for large ones and
/// for minimised ones: a small one is not moved by a bar.
fn left_at(at: Rect, now: Rect, far: i32, by_bars: bool) -> bool {
    let by_bars = by_bars && far == FITTED && (now.y - at.y).abs() <= BAR && (-BAR..=far).contains(&(now.h - at.h));
    near_by(at, if by_bars { Rect { y: at.y, h: at.h, ..now } } else { now }, far)
}

/// Windows moves small windows up when a bar at the top goes: straight up, and the size stays.
fn pushed(at: Rect, now: Rect, far: i32) -> bool {
    far == FITTED && (now.y - at.y).abs() <= BAR && near(Rect { y: now.y, ..at }, now)
}

/// True: it will be maximised.
fn maximise_in(h: HWND, always: bool, far: i32, order: &mut Order) -> bool {
    let Some(before) = unpack_place(read(h, ZOOM)) else { return false };
    let iconic = unsafe { IsIconic(h) }.as_bool();
    let now = if iconic { placement(h).map(|p| p.0) } else { rect_of(h) };
    let stands = unpack_place(read(h, AT)).zip(now).is_some_and(|(at, now)| left_at(at, now, far, true));
    let (show, more) = if iconic {
        (SW_SHOWMINNOACTIVE, WPF_RESTORETOMAXIMIZED)
    } else if !unsafe { IsWindowVisible(h) }.as_bool() {
        (SW_HIDE, Default::default())
    } else {
        (SW_SHOWMAXIMIZED, Default::default())
    };
    // Otherwise somebody has moved it since then, so it is where it should be.
    let grows = (always || stands || maximised(h)) && place(h, show, more, before, order) && show == SW_SHOWMAXIMIZED;
    // Last: when this process is ended before, the next one finds it and does it again.
    wipe(h, ZOOM);
    grows
}

/// Somebody has moved it or given it another size since we moved it down for its strip: there it stays, also when all is put back.
pub(crate) fn keep(h: HWND, s: &Scene) {
    if s.mark.is_some_and(|m| m.by > 0 && !m.holds(s.window)) {
        mark(h, Mark::unmoved(s.window));
    }
}

/// Takes the line around the window away: it would run between the app and its strip. False when there is no mark on it.
pub(crate) fn wear(h: HWND, s: &Scene) -> bool {
    let marked = s.mark.is_some() || mark(h, Mark::unmoved(s.window));
    if marked {
        no_edge(h);
    }
    marked
}

/// Again and again: `frames` gives the window its line back when the theme changes.
pub(crate) fn no_edge(h: HWND) -> bool {
    set_edge(h, NONE)
}

fn set_edge(h: HWND, colour: u32) -> bool {
    unsafe { DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, (&raw const colour).cast(), 4) }.is_ok()
}

/// Puts the window back where it was, if it still is where we put it, and takes the marks off. Nothing without a mark.
pub(crate) fn undo(h: HWND) {
    undo_in(h, HERE, &mut Order::now());
}

/// True: it will be maximised.
fn undo_in(h: HWND, far: i32, order: &mut Order) -> bool {
    // Each of them by itself: another process may have been ended while it took them off.
    if [MARK, ZOOM, AT].into_iter().all(|what| read(h, what) == 0) {
        return false;
    }
    let (mark, large) = (mark_of(h), read(h, ZOOM) != 0);
    let _px = sys::PhysicalPixels::enter();
    let mut grows = false;
    if large {
        grows = maximise_in(h, false, far, order);
    } else if let Some(mark) = mark {
        let (iconic, big) = (unsafe { IsIconic(h) }.as_bool(), maximised(h));
        let up = |r: Rect| Rect { y: r.y - mark.by, h: r.h + mark.cut, ..r };
        let home = |r: Rect| up(if mark.holds(r) { r } else { mark.at });
        if iconic || big {
            // It is not there itself now, but Windows remembers the place we gave it. Only that place changes.
            if let Some((r, more)) = placement(h).filter(|(r, _)| mark.by > 0 && left_at(mark.at, *r, far, true)) {
                tell(h, small_places::NOTHING_ELSE, if iconic { more } else { Default::default() }, counted_by_windows(h, home(r)));
            }
        } else if let Some(window) = rect_of(h).filter(|r| mark.by > 0 && !near(up(mark.at), *r)) {
            // One that is back already stays: the process that did it was ended before it took the mark off.
            if pushed(mark.at, window, far) {
                put(h, up(window));
            } else if left_at(mark.at, window, far, false) {
                put(h, home(window));
            }
        }
    }
    let framed = !unsafe { GetPropW(h, w!("MacIntoPcFrame")) }.is_invalid();
    set_edge(h, edge_back(framed.then(|| frames::is_dark(h, false))));
    [MARK, AT].into_iter().for_each(|what| wipe(h, what));
    grows
}

/// All of these, given from the front to the back. The order of all windows is the same afterwards. At a normal end too the bars
/// change before this: the taskbar is back first, whatever else happens.
pub(crate) fn undo_all(windows: Vec<HWND>) {
    let far = FITTED;
    let (front, mut order) = (unsafe { GetForegroundWindow() }, Order::now());
    let grow: Vec<HWND> = windows.into_iter().rev().filter(|&h| undo_in(h, far, &mut order)).collect();
    if order.moved.is_empty() {
        return;
    }
    settle(&order, &grow);
    // Windows gives the keys to one that is maximised when its program had them. They go back to the window that had them.
    let keys = unsafe { GetForegroundWindow() };
    if !front.is_invalid() && keys != front && (keys.is_invalid() || order.moved.contains(&keys)) {
        let _ = unsafe { SetForegroundWindow(front) };
        order.moved.push(front);
        settle(&order, &grow);
    }
}

/// Until all of these are maximised and all windows are in their order. A program that hangs is not waited for: it does both
/// when it is awake again.
fn settle(order: &Order, grow: &[HWND]) {
    let (begin, mut last, mut small, mut calm) = (Instant::now(), Instant::now(), 0, 0);
    while calm < 3 && last.elapsed() < Duration::from_millis(250) && begin.elapsed() < Duration::from_millis(800) {
        std::thread::sleep(Duration::from_millis(5));
        let now = grow.iter().filter(|h| sys::is_window(**h) && !maximised(**h)).count();
        let right = order.again();
        if now != small || !right {
            last = Instant::now();
        }
        small = now;
        calm = if right && small == 0 { calm + 1 } else { 0 };
    }
}

/// Puts back every window that a Mac_into_pc which is gone has moved or changed. Called by the helper after a crash and at each start.
pub fn restore() {
    undo_all(windows_list::top_level());
}

/// How a window stands, for trials.
#[derive(Debug, Clone, PartialEq)]
pub struct Measured {
    pub window: Rect,
    /// What can be seen of it.
    pub seen: Rect,
    /// The room on its screen.
    pub work: Rect,
    /// Maximised by Windows, and large by us.
    pub maximised: bool,
    pub zoomed: bool,
    pub marked: bool,
    /// How far it is moved down now.
    pub moved: i32,
    pub strip: Option<Rect>,
    /// The strip is directly behind the window.
    pub behind: bool,
    /// What the patch above the window hides: its buttons, or only the line at its upper edge.
    pub covered: Option<Rect>,
    pub corrections: u32,
}

/// The patch says on itself what it covers, for trials.
const COVERS: PCWSTR = w!("MacIntoPcPatch");
const WHOSE: PCWSTR = w!("MacIntoPcPatchOf");
pub(crate) fn tell_cover(patch: HWND, target: HWND, covers: Rect) {
    write(patch, WHOSE, sys::raw(target) as u64);
    write(patch, COVERS, pack_place(covers));
}
fn cover_on(h: HWND) -> Option<Rect> {
    let mut all = windows_list::top_level().into_iter().filter(|&w| lights::is_overlay(w) && unsafe { IsWindowVisible(w) }.as_bool());
    all.find(|&w| read(w, WHOSE) == sys::raw(h) as u64).and_then(|w| unpack_place(read(w, COVERS)))
}

pub fn measured(hwnd: i64) -> Option<Measured> {
    let _px = sys::PhysicalPixels::enter();
    let h = sys::hwnd(hwnd);
    let (window, (_, work), mark) = (rect_of(h)?, screen_of(h)?, mark_of(h));
    let strip = lights::overlay(hwnd).map(sys::hwnd).filter(|s| mark.is_some() && unsafe { IsWindowVisible(*s) }.as_bool());
    Some(Measured {
        window,
        seen: seen_of(h, window),
        work,
        maximised: maximised(h),
        zoomed: zoomed(hwnd),
        marked: mark.is_some(),
        moved: mark.filter(|m| m.holds(window)).map_or(0, |m| m.by),
        strip: strip.and_then(rect_of),
        behind: strip.is_some_and(|s| lights::is_right_below(h, s)),
        covered: cover_on(h),
        corrections: CORRECTIONS.load(Ordering::Relaxed),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::sync::{mpsc, Arc};
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};

    const SCREEN: Rect = Rect { x: 0, y: 0, w: 1920, h: 1080 };
    /// Our menu bar is above, the Dock below.
    const WORK: Rect = Rect { x: 0, y: 30, w: 1920, h: 970 };

    fn facts() -> Facts<'static> {
        Facts { dressable: true, own_bar: true, full_screen: false, ex: 0, class: "Chrome_WidgetWin_1", tells: true, wide: 900, scale: 1.0 }
    }

    /// A window with an invisible edge at its sides and below, as Windows 11 makes them: 7 of 8 css px, the last is the line.
    fn scene_at(seen: Rect, work: Rect, scale: f32) -> Scene {
        let (line, e) = (css(1.0, scale), css(8.0, scale) - css(1.0, scale));
        let window = Rect { x: seen.x - e, w: seen.w + 2 * e, h: seen.h + e, ..seen };
        Scene { window, seen, work, zoomed: false, resizable: true, steered: false, scale, line, mark: None }
    }

    fn maximised_at(work: Rect, scale: f32) -> Scene {
        let e = css(8.0, scale);
        let window = Rect { x: work.x - e, y: work.y - e, w: work.w + 2 * e, h: work.h + 2 * e };
        Scene { window, seen: window, zoomed: true, ..scene_at(work, work, scale) }
    }

    /// The same scene after the window made room.
    fn moved(s: &Scene) -> Scene {
        let Plan::Move { to, by, cut } = plan(s, None) else { panic!("no move: {s:?}") };
        let seen = Rect { y: s.seen.y + to.y - s.window.y, h: s.seen.h + to.h - s.window.h, ..s.seen };
        Scene { window: to, seen, mark: Some(Mark { at: to, by, cut }), ..*s }
    }

    fn stays(s: &Scene, large: Option<Large>) -> Rect {
        let Plan::Stay { strip } = plan(s, large) else { panic!("it does not stay: {:?}", plan(s, large)) };
        strip
    }

    #[test]
    fn which_windows_get_a_strip() {
        assert!(gets_strip(&facts()));
        assert!(!gets_strip(&Facts { own_bar: false, ..facts() }), "it has a title bar of Windows");
        assert!(!gets_strip(&Facts { full_screen: true, ..facts() }));
        assert!(!gets_strip(&Facts { dressable: false, ..facts() }), "administrator, remote desktop, shell");
        assert!(!gets_strip(&Facts { ex: WS_EX_TOOLWINDOW.0, ..facts() }) && !gets_strip(&Facts { ex: WS_EX_LAYOUTRTL.0, ..facts() }));
        assert!(!gets_strip(&Facts { class: "UnityWndClass", ..facts() }) && !gets_strip(&Facts { class: "SDL_app", ..facts() }));
        for scale in [1.0, 1.5, 2.0f32] {
            for (tells, least) in [(true, 120.0), (false, 200.0)] {
                let wide = (least * scale) as i32;
                assert!(gets_strip(&Facts { tells, wide, scale, ..facts() }) && !gets_strip(&Facts { tells, wide: wide - 1, scale, ..facts() }));
            }
        }
    }

    #[test]
    fn above_a_normal_window_the_strip_is_as_wide_as_what_is_seen() {
        for (scale, high, under) in [(1.0, 28, 12), (1.5, 42, 18), (2.0, 56, 24)] {
            let seen = Rect { x: 300, y: 200, w: 900, h: 600 };
            assert_eq!(stays(&scene_at(seen, WORK, scale), None), Rect { x: 300, y: 200 - high, w: 900, h: high + under });
            // Exactly enough room, and one pixel less.
            let edge = Rect { y: WORK.y + high, ..seen };
            assert_eq!(stays(&scene_at(edge, WORK, scale), None).y, WORK.y);
            assert!(matches!(plan(&scene_at(Rect { y: edge.y - 1, ..seen }, WORK, scale), None), Plan::Move { .. }));
        }
    }

    #[test]
    fn a_window_at_the_upper_edge_makes_room_once() {
        for (scale, high) in [(1.0, 28), (1.5, 42), (2.0, 56)] {
            for y in [WORK.y, WORK.y + 10] {
                let s = scene_at(Rect { x: 300, y, w: 900, h: 500 }, WORK, scale);
                let Plan::Move { to, by, cut } = plan(&s, None) else { panic!("{y}") };
                assert_eq!((to, by, cut), (Rect { y: y + high, ..s.window }, high, 0));
                let after = moved(&s);
                assert_eq!(stays(&after, None), Rect { x: 300, y, w: 900, h: high + css(12.0, scale) });
                assert_eq!(after.mark.map(|m| m.home(after.window)), Some(s.window), "and back");
            }
            // Half of the screen: the lower edge stays.
            let half = scene_at(Rect { x: 0, y: WORK.y, w: 960, h: WORK.h }, WORK, scale);
            let after = moved(&half);
            assert_eq!(after.seen, Rect { y: WORK.y + high, h: WORK.h - high, ..half.seen });
            assert_eq!(stays(&after, None).y, WORK.y);
            assert_eq!(after.mark.map(|m| m.home(after.window)), Some(half.window));
            // One that cannot be resized is only moved. One that was pulled out at the top comes back in whole.
            assert_eq!(moved(&Scene { resizable: false, ..half }).window.h, half.window.h);
            let high_up = scene_at(Rect { x: 300, y: WORK.y - 100, w: 900, h: 500 }, WORK, scale);
            assert_eq!(moved(&high_up).seen.y, WORK.y + high);
            // The pointer has it: nobody pulls against the hand.
            assert!(matches!(plan(&Scene { steered: true, ..half }, None), Plan::Stay { .. }));
        }
    }

    #[test]
    fn a_maximised_window_becomes_a_large_one_below_its_strip() {
        for (scale, high) in [(1.0, 28), (1.5, 42), (2.0, 56)] {
            for work in [SCREEN, WORK, Rect { x: -2560, y: -400, w: 2560, h: 1400 }] {
                let s = maximised_at(work, scale);
                let Plan::Enlarge(to) = plan(&s, None) else { panic!("{:?}", plan(&s, None)) };
                // What is seen of it then is exactly the room below the strip.
                let room = Rect { y: work.y + high, h: work.h - high, ..work };
                let after = scene_at(room, work, scale);
                assert_eq!(to, after.window, "{scale}");
                let asked = Large::ask(None, to);
                assert_eq!(stays(&after, Some(asked)), Rect { h: high + css(12.0, scale), ..work });
                assert_eq!(plan(&Scene { steered: true, ..s }, None), Plan::Wait);
                // The program maximises it once more: the earlier place.
                assert_eq!(plan(&s, Some(asked.came())), Plan::Home);
                // The Dock went away, or it is on another screen: the new room.
                let more = Rect { h: work.h + 60, ..work };
                let Plan::Enlarge(new) = plan(&Scene { work: more, ..after }, Some(asked.came())) else { panic!("it does not fit any more") };
                assert_eq!((new.y, new.h), (to.y, to.h + 60));
                // Moved by keys or by the program itself.
                let away = scene_at(Rect { x: work.x + 200, w: 700, ..room }, work, scale);
                assert_eq!(plan(&away, Some(asked.came())), Plan::Ended);
            }
        }
    }

    #[test]
    fn a_size_that_does_not_stick_is_asked_for_three_times() {
        let s = maximised_at(WORK, 1.0);
        // It stays maximised, or it becomes smaller than it should.
        for after in [s, scene_at(Rect { x: 0, y: 58, w: 800, h: 600 }, WORK, 1.0)] {
            let mut large = None;
            for n in 1..=3 {
                let Plan::Enlarge(to) = plan(if n == 1 { &s } else { &after }, large) else { panic!("{n}") };
                large = Some(Large::ask(large, to));
            }
            assert_eq!(plan(&after, large), Plan::Refused);
        }
        // Another size is still the same wish, until it once had the size.
        let first = Large::ask(None, WORK);
        assert_eq!((Large::ask(Some(first), WORK).tries, Large::ask(Some(first), SCREEN).tries, Large::ask(Some(first.came()), WORK).tries), (2, 2, 1));
    }

    #[test]
    fn a_second_screen_to_the_left_and_above_counts_the_same() {
        let work = Rect { x: -2560, y: -400, w: 2560, h: 1400 };
        let s = scene_at(Rect { x: -2000, y: -390, w: 900, h: 600 }, work, 1.5);
        assert_eq!(moved(&s).seen.y, -390 + 42);
        let free = scene_at(Rect { x: -2000, y: -100, w: 900, h: 600 }, work, 1.5);
        assert_eq!(stays(&free, None), Rect { x: -2000, y: -142, w: 900, h: 60 });
        // On the lower screen the strip does not reach into the upper one.
        let below = scene_at(Rect { x: 100, y: 0, w: 900, h: 600 }, SCREEN, 1.0);
        assert_eq!(moved(&below).seen.y, 28);
    }

    #[test]
    fn the_marks_keep_everything_and_hold_only_where_the_window_was_left() {
        let far = Rect { x: -2560, y: -1, w: 3840, h: 2160 };
        for m in [Mark { at: far, by: 56, cut: 56 }, Mark { at: far, by: 28, cut: 0 }, Mark::unmoved(far)] {
            assert_eq!(Mark::unpack(m.pack(), unpack_place(pack_place(m.at))), Some(m));
        }
        assert_eq!((Mark::unpack(0, Some(far)), Mark::unpack(1, None), unpack_place(0)), (None, None, None));
        assert!(pack_place(Rect { x: 0, y: 0, w: 0, h: 0 }) != 0);
        let m = Mark { at: Rect { x: 200, y: 58, w: 900, h: 400 }, by: 28, cut: 0 };
        assert!(m.holds(m.at) && m.holds(Rect { y: 59, ..m.at }) && !Mark { by: 0, ..m }.holds(m.at));
        for moved in [Rect { y: 90, ..m.at }, Rect { x: 260, ..m.at }, Rect { w: 700, ..m.at }] {
            assert!(!m.holds(moved) && m.home(moved) == moved);
        }
    }

    #[test]
    fn five_corrections_in_three_seconds_are_the_last() {
        let (start, ms) = (Instant::now(), Duration::from_millis);
        let mut f = Fight::default();
        for n in 0..5 {
            assert_eq!(f.go(start + ms(n * 500)), Turn::Now, "{n}");
            assert_eq!(f.go(start + ms(n * 500 + 100)), Turn::Soon, "the last one is still on its way");
        }
        assert_eq!(f.go(start + ms(2500)), Turn::Lost);
        assert!(f.lost() && f.go(start + ms(3_600_000)) == Turn::Lost, "for good");
        // Somebody who pushes a window to the top all day is no fight. The steps of one correction count once.
        let mut calm = Fight::default();
        for n in 0..200 {
            assert_eq!((calm.go(start + ms(n * 11_000)), calm.again(start + ms(n * 11_000 + 400))), (Turn::Now, Turn::Now));
        }
    }

    #[test]
    fn a_window_that_the_user_moves_by_hand_is_no_fight() {
        let (start, ms) = (Instant::now(), Duration::from_millis);
        let mut f = Fight::default();
        for n in 0..50 {
            f.by_hand();
            assert_eq!(f.go(start + ms(n * 400)), Turn::Now, "pushed to the top again and again: {n}");
        }
        // One that fights on is tried again three times, then never.
        let mut f = Fight::default();
        let (mut now, mut corrections) = (start, 0);
        for _ in 0..10 {
            for _ in 0..20 {
                now += ms(400);
                corrections += u32::from(f.go(now) == Turn::Now);
            }
            assert!(f.lost());
            f.by_hand();
        }
        assert!(f.lost() && corrections == 4 * 5, "{corrections}");
    }

    #[test]
    fn three_quarters_of_the_room_in_its_middle() {
        for scale in [1.0, 1.5] {
            let s = scene_at(WORK, WORK, scale);
            let r = three_quarters(&s);
            let e = s.seen.x - s.window.x;
            assert_eq!((r.w - 2 * e, r.h - e, r.x + e), (1440, 727, 240));
            assert!(r.y >= WORK.y + height(scale) && r.y + r.h - e <= WORK.y + WORK.h, "{r:?}");
        }
    }

    // ------------------------------------------------------------ drawn corners

    /// The upper right corner of a window, 200 x 44 css px, drawn with soft edges.
    pub(crate) struct Paper { pub(crate) w: i32, pub(crate) h: i32, pub(crate) scale: f32, px: Vec<[f32; 3]> }
    impl Paper {
        pub(crate) fn new(scale: f32, ground: [u8; 3]) -> Paper {
            let (w, h) = (css(200.0, scale), css(44.0, scale));
            Paper { w, h, scale, px: vec![ground.map(f32::from); (w * h) as usize] }
        }
        /// `far`: how far a point, in css px, is outside of the thing.
        fn ink(&mut self, c: [u8; 3], far: impl Fn(f32, f32) -> f32) {
            for i in 0..self.w * self.h {
                let (x, y) = (((i % self.w) as f32 + 0.5) / self.scale, ((i / self.w) as f32 + 0.5) / self.scale);
                let a = (0.5 - far(x, y) * self.scale).clamp(0.0, 1.0);
                for (v, c) in self.px[i as usize].iter_mut().zip(c) {
                    *v += (c as f32 - *v) * a;
                }
            }
        }
        fn stroke(&mut self, c: [u8; 3], a: (f32, f32), b: (f32, f32)) {
            self.ink(c, |x, y| {
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
                (x - a.0 - dx * t).hypot(y - a.1 - dy * t) - 0.55
            });
        }
        fn area(&mut self, c: [u8; 3], (l, t, r, b): (f32, f32, f32, f32)) {
            self.ink(c, |x, y| (l - x).max(x - r).max(t - y).max(y - b));
        }
        fn frame(&mut self, c: [u8; 3], (l, t, r, b): (f32, f32, f32, f32)) {
            for (from, to) in [((l, t), (r, t)), ((r, t), (r, b)), ((r, b), (l, b)), ((l, b), (l, t))] {
                self.stroke(c, from, to);
            }
        }
        fn disc(&mut self, c: [u8; 3], (cx, cy): (f32, f32), radius: f32) {
            self.ink(c, |x, y| (x - cx).hypot(y - cy) - radius);
        }
        fn ring(&mut self, c: [u8; 3], (cx, cy): (f32, f32), radius: f32) {
            self.ink(c, |x, y| ((x - cx).hypot(y - cy) - radius).abs() - 0.55);
        }
        /// The signs of the icon font of Windows, with round corners. `large`: two, one behind the other.
        fn round_frame(&mut self, c: [u8; 3], (cx, cy): (f32, f32), large: bool) {
            let edge = |x: f32, y: f32, (cx, cy): (f32, f32), half: f32| {
                let (dx, dy) = ((x - cx).abs() - half + 1.5, (y - cy).abs() - half + 1.5);
                dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - 1.5
            };
            if large {
                self.ink(c, |x, y| edge(x, y, (cx - 1.0, cy + 1.0), 3.9).abs() - 0.55);
                self.ink(c, |x, y| (edge(x, y, (cx + 1.0, cy - 1.0), 3.9).abs() - 0.55).max(1.3 - edge(x, y, (cx - 1.0, cy + 1.0), 3.9)));
            } else {
                self.ink(c, |x, y| edge(x, y, (cx, cy), 4.6).abs() - 0.55);
            }
        }
        fn cross(&mut self, c: [u8; 3], (x, y): (f32, f32), half: f32) {
            self.stroke(c, (x - half, y - half), (x + half, y + half));
            self.stroke(c, (x - half, y + half), (x + half, y - half));
        }
        pub(crate) fn rgba(&self) -> Vec<u8> {
            self.px.iter().flat_map(|c| [c[0].round() as u8, c[1].round() as u8, c[2].round() as u8, 255]).collect()
        }
        fn found(&self) -> Option<Signs> {
            signs(&self.rgba(), self.w, self.h, self.scale)
        }
    }

    pub(crate) const DARK: ([u8; 3], [u8; 3]) = ([30, 31, 34], [181, 186, 193]);
    const LIGHT: ([u8; 3], [u8; 3]) = ([243, 243, 245], [60, 62, 68]);

    /// A title bar `2 * cy` high with buttons at this distance, on another ground below it. `large`: with the sign of a
    /// maximised window, two frames one behind the other.
    pub(crate) fn corner(scale: f32, (ground, ink): ([u8; 3], [u8; 3]), each: f32, cy: f32, large: bool) -> Paper {
        let mut p = Paper::new(scale, ground);
        p.area(ground.map(|v| if v > 128 { v - 22 } else { v + 20 }), (0.0, 2.0 * cy, 200.0, 60.0));
        let at = |n: f32| 200.0 - each * n;
        p.stroke(ink, (at(2.5) - 5.0, cy), (at(2.5) + 5.0, cy));
        if large {
            p.frame(ink, (at(1.5) - 5.0, cy - 3.0, at(1.5) + 3.0, cy + 5.0));
            p.stroke(ink, (at(1.5) - 2.0, cy - 5.0), (at(1.5) + 5.0, cy - 5.0));
            p.stroke(ink, (at(1.5) + 5.0, cy - 5.0), (at(1.5) + 5.0, cy + 2.0));
        } else {
            p.frame(ink, (at(1.5) - 4.5, cy - 4.5, at(1.5) + 4.5, cy + 4.5));
        }
        p.cross(ink, (at(0.5), cy), 4.7);
        p
    }

    #[test]
    fn three_buttons_are_seen_in_light_and_dark_at_every_scale() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for look in [DARK, LIGHT] {
                for (each, cy) in [(46.0, 16.0), (28.0, 11.0), (40.0, 20.0)] {
                    for large in [false, true] {
                        let mut p = corner(scale, look, each, cy, large);
                        // The line of Chromium, and the strip beside the round corner of the window.
                        p.area([0, 120, 215], (0.0, 0.0, 200.0, 1.0 / scale));
                        p.area([200, 40, 40], (200.0 - 2.0, 0.0, 200.0, 2.0));
                        let s = p.found().unwrap_or_else(|| panic!("{scale} {each} {large}"));
                        assert!((s.wide - css(3.0 * each, scale)).abs() <= css(1.5, scale) + 1 && s.top == 0, "{scale} {each}: {s:?}");
                        assert!((s.high - css(2.0 * cy, scale)).abs() <= css(1.0, scale) + 1 && s.ground == look.0, "{scale} {cy}: {s:?}");
                    }
                }
            }
        }
    }

    /// Name, picture, and whether the buttons are to be found.
    pub(crate) fn other_corners(scale: f32, look: ([u8; 3], [u8; 3])) -> Vec<(&'static str, Paper, bool)> {
        let (ground, ink) = look;
        let field = ground.map(|v| if v > 128 { v - 40 } else { v + 40 });
        let bare = || Paper::new(scale, ground);
        let mut all = Vec::new();
        // Beside the buttons they do no harm.
        let mut p = corner(scale, look, 40.0, 16.0, false);
        p.area(field, (-10.0, 6.0, 30.0, 26.0));
        p.disc([210, 120, 60], (55.0, 16.0), 12.0);
        all.push(("a search field and an avatar beside them", p, true));
        let mut p = bare();
        p.frame(ink, (200.0 - 73.5, 11.5, 200.0 - 64.5, 20.5));
        p.cross(ink, (200.0 - 23.0, 16.0), 4.7);
        all.push(("two buttons only", p, false));
        let mut p = bare();
        p.area(field, (20.0, 6.0, 150.0, 30.0));
        p.cross(ink, (138.0, 18.0), 4.0);
        p.cross(ink, (180.0, 18.0), 4.7);
        all.push(("a search field there", p, false));
        let mut p = corner(scale, look, 46.0, 16.0, false);
        p.disc([210, 120, 60], (200.0 - 69.0, 16.0), 13.0);
        all.push(("an avatar there", p, false));
        let mut p = bare();
        for x in [30.0, 76.0, 122.0, 168.0] {
            p.stroke(ink, (x - 26.0, 18.0), (x - 14.0, 18.0));
            p.cross(ink, (x, 18.0), 4.0);
        }
        p.stroke(ink, (186.0, 18.0), (196.0, 18.0));
        p.stroke(ink, (191.0, 13.0), (191.0, 23.0));
        all.push(("a tab bar with an x", p, false));
        let mut p = corner(scale, look, 46.0, 16.0, false);
        p.area([196, 43, 28], (200.0 - 46.0, 0.0, 200.0, 32.0));
        p.cross([255, 255, 255], (200.0 - 23.0, 16.0), 4.7);
        all.push(("the pointer is on close", p, false));
        let mut p = corner(scale, look, 46.0, 16.0, false);
        p.stroke(ink, (100.0, 8.0), (100.0, 24.0));
        all.push(("something between them", p, false));
        let mut p = corner(scale, look, 20.0, 16.0, false);
        p.area(field, (0.0, 0.0, 1.0, 1.0));
        all.push(("too near together", p, false));
        // A minus and an x of a tool bar with something else between them. Only the first two are buttons of a window.
        type Sign = fn(&mut Paper, [u8; 3]);
        let signs: [(&'static str, Sign); 12] = [
            ("round corners", |p, c| p.round_frame(c, (140.0, 16.0), false)),
            ("round corners, large", |p, c| p.round_frame(c, (140.0, 16.0), true)),
            ("minus, plus, x", |p, c| {
                p.stroke(c, (134.5, 16.0), (145.5, 16.0));
                p.stroke(c, (140.0, 10.5), (140.0, 21.5));
            }),
            ("minus, search, x", |p, c| {
                p.ring(c, (138.5, 14.5), 4.4);
                p.stroke(c, (141.8, 17.8), (145.5, 21.5));
            }),
            ("minus, pin, x", |p, c| {
                for (a, b) in [((141.5, 10.5), (145.5, 14.5)), ((145.5, 14.5), (142.5, 16.5)), ((142.5, 16.5), (141.0, 20.0)), ((141.0, 20.0), (136.0, 15.0)), ((136.0, 15.0), (139.5, 13.5)), ((139.5, 13.5), (141.5, 10.5)), ((138.5, 17.5), (134.5, 21.5))] {
                    p.stroke(c, a, b);
                }
            }),
            ("minus, full screen, x", |p, c| {
                p.stroke(c, (135.0, 21.0), (145.0, 11.0));
                for (corner, x, y) in [((145.0, 11.0), 140.5, 15.5), ((135.0, 21.0), 139.5, 16.5)] {
                    p.stroke(c, corner, (x, corner.1));
                    p.stroke(c, corner, (corner.0, y));
                }
            }),
            ("minus, gear, x", |p, c| {
                p.ring(c, (140.0, 16.0), 5.0);
                p.ring(c, (140.0, 16.0), 2.0);
            }),
            ("minus, circle, x", |p, c| p.ring(c, (140.0, 16.0), 4.8)),
            ("minus, full square, x", |p, c| p.area(c, (135.0, 11.0, 145.0, 21.0))),
            ("minus, calendar, x", |p, c| {
                p.frame(c, (135.0, 11.0, 145.0, 21.0));
                p.stroke(c, (135.0, 14.0), (145.0, 14.0));
            }),
            ("minus, picture, x", |p, c| {
                p.frame(c, (135.0, 11.0, 145.0, 21.0));
                p.stroke(c, (136.0, 20.0), (140.0, 15.0));
                p.stroke(c, (140.0, 15.0), (144.0, 20.0));
            }),
            ("minus, open box, x", |p, c| {
                for (a, b) in [((139.0, 11.0), (135.0, 11.0)), ((135.0, 11.0), (135.0, 21.0)), ((135.0, 21.0), (145.0, 21.0)), ((145.0, 21.0), (145.0, 17.0))] {
                    p.stroke(c, a, b);
                }
            }),
        ];
        for (n, (name, draw)) in signs.into_iter().enumerate() {
            let mut p = bare();
            p.stroke(ink, (95.0, 16.0), (105.0, 16.0));
            draw(&mut p, ink);
            p.cross(ink, (180.0, 16.0), 4.7);
            all.push((name, p, n < 2));
        }
        all.push(("nothing", bare(), false));
        all
    }

    #[test]
    fn what_only_looks_like_buttons_is_left_alone() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for look in [DARK, LIGHT] {
                for (name, p, there) in other_corners(scale, look) {
                    let s = p.found();
                    assert_eq!(s.is_some(), there, "{name} at {scale}: {s:?}");
                    assert!(s.is_none_or(|s| (s.wide - css(120.0, scale)).abs() <= css(1.5, scale) + 1), "{name} at {scale}: {s:?}");
                }
            }
        }
        // A picture: hundreds of colours, and noise.
        let noise: Vec<u8> = (0..200u32 * 44).flat_map(|i| [(i * 7919 % 251) as u8, (i * 104_729 % 241) as u8, (i * 31 % 239) as u8, 255]).collect();
        assert_eq!((signs(&noise, 200, 44, 1.0), signs(&noise, 200, 45, 1.0), signs(&[], 0, 0, 1.0)), (None, None, None));
    }

    #[test]
    fn buttons_have_to_be_seen_twice_at_the_same_place() {
        let at = |wide| Some(Signs { wide, top: 0, high: 32, ground: [30; 3] });
        let mut s = Sight::default();
        assert!(s.about((900, 600), [30; 3]) && !s.about((900, 600), [33; 3]));
        assert!(s.saw(at(120)) && s.known().is_none());
        assert!(s.saw(at(138)) && s.known().is_none(), "another place");
        assert!(!s.saw(None) && s.saw(at(138)) && s.known().is_none(), "not one after the other");
        assert!(!s.saw(at(138)) && s.known() == at(138) && s.rests());
        assert!(s.about((900, 700), [30; 3]) && s.known().is_none() && !s.rests(), "another size");
        assert!(s.about((900, 700), [60; 3]), "another colour");
        for _ in 0..10 {
            assert!(!s.rests() && !s.saw(None));
        }
        assert!(s.rests(), "it has none");
        s.anew();
        assert!(!s.rests());
    }

    #[test]
    fn the_cover_hides_the_line_and_the_buttons_and_nothing_else() {
        let (w, h) = (300, 40);
        let p = cover(w, h, [10, 20, 30], Some((Rect { x: 200, y: 0, w: 100, h: 40 }, [50, 60, 70])), 7.0);
        let at = |x: i32, y: i32| <[u8; 4]>::try_from(&p[((y * w + x) * 4) as usize..][..4]).expect("four");
        assert!((0..200).all(|x| at(x, 0) == [30, 20, 10, 255] && at(x, 1) == [30, 20, 10, 255] && at(x, 2) == [0; 4]));
        assert!((2..40).all(|y| at(199, y) == [0; 4] && at(200, y) == [70, 60, 50, 255]));
        assert_eq!((at(299, 0)[3], at(299, 39)[3]), (0, 255));
        assert_eq!(cover(w, 2, [10, 20, 30], None, 7.0).as_chunks::<4>().0, [[30, 20, 10, 255]; 600]);
    }

    #[test]
    fn the_patch_is_whole_but_for_the_corner_and_the_line_is_fine() {
        let p = patch(40, 20, [10, 20, 30], 8.0);
        let at = |x: usize, y: usize| <[u8; 4]>::try_from(&p[(y * 40 + x) * 4..][..4]).expect("four");
        assert_eq!((at(0, 0), at(39, 19), at(20, 10)), ([30, 20, 10, 255], [30, 20, 10, 255], [30, 20, 10, 255]));
        assert_eq!(at(39, 0)[3], 0);
        assert!(patch(40, 20, [10, 20, 30], 0.0).as_chunks::<4>().0.iter().all(|c| c[3] == 255));
        let mut p = patch(40, 20, [200, 200, 200], 0.0);
        hairline(&mut p, 40, 14, 1.0, false);
        let row = |y: usize| p[y * 160];
        assert!(row(13) < 200 && row(12) == 200 && row(14) == 200);
        assert!(is_dark([32, 32, 32]) && !is_dark([243, 243, 243]));
    }

    // ------------------------------------------------------------ with windows on a desktop of the test, which nobody sees

    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateDesktopW(name: PCWSTR, device: *const u16, mode: *const u8, flags: u32, access: u32, security: *const u8) -> HANDLE;
        fn SetThreadDesktop(desk: HANDLE) -> i32;
    }

    /// From now on this thread lives on a desktop of its own: its windows can be shown there, and are not on the screen. It
    /// goes away with the process. The name is for another thread or process that joins it.
    pub(crate) fn unseen_desk(join: Option<&str>) -> String {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = join.map_or_else(|| format!("MacIntoPcTest{}x{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)), str::to_string);
        let wide = sys::wide(&name);
        #[link(name = "imm32")]
        unsafe extern "system" {
            fn ImmDisableIME(thread: u32) -> i32;
        }
        unsafe {
            // On such a desktop Windows runs a text input helper in this process. Now and then it never ends, and then the thread
            // of the test does not end either. No test types anything.
            ImmDisableIME(u32::MAX);
            const ALL: u32 = 0x1000_0000; // GENERIC_ALL
            let desk = CreateDesktopW(PCWSTR(wide.as_ptr()), std::ptr::null(), std::ptr::null(), 0, ALL, std::ptr::null());
            assert!(!desk.is_invalid() && SetThreadDesktop(desk) != 0, "a desktop for the test");
        }
        name
    }

    /// Programs with their own title bar: the inside is the whole window, and they answer for three buttons at the upper right.
    pub(crate) const PLAIN: isize = 0;
    /// It takes 300 ms for each answer.
    pub(crate) const LATE: isize = 1;
    /// It cannot be moved while it is maximised, like the programs made with Chromium.
    pub(crate) const FIRM: isize = 2;
    /// It is never wider than 800.
    pub(crate) const SMALL: isize = 3;
    /// It maximises itself again whenever it is not.
    pub(crate) const STUBBORN: isize = 4;
    /// It draws its buttons in a page and answers for none of them.
    pub(crate) const SILENT: isize = 5;

    pub(crate) unsafe extern "system" fn own_bar(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        let kind = unsafe { GetWindowLongPtrW(h, GWLP_USERDATA) };
        const STATE_CHANGED: u32 = 0x8000; // Windows itself minimises, maximises or restores
        match msg {
            WM_NCCALCSIZE => LRESULT(0),
            WM_NCHITTEST => {
                if kind == LATE {
                    std::thread::sleep(Duration::from_millis(300));
                }
                if kind == SILENT {
                    return LRESULT(HTCLIENT as isize);
                }
                let r = rect_of(h).unwrap_or(Rect { x: 0, y: 0, w: 0, h: 0 });
                let (x, y) = (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32);
                let hit = [HTCLOSE, HTMAXBUTTON, HTMINBUTTON].get(((r.x + r.w - 1 - x).max(0) / 60) as usize).copied();
                LRESULT(if y - r.y < 50 { hit.unwrap_or(HTCAPTION) } else { HTCLIENT } as isize)
            }
            WM_WINDOWPOSCHANGING if lp.0 != 0 => {
                // SAFETY: Windows gives a WINDOWPOS that may be written.
                let p = unsafe { &mut *(lp.0 as *mut WINDOWPOS) };
                if kind == FIRM && maximised(h) && p.flags.0 & STATE_CHANGED == 0 {
                    p.flags |= SWP_NOMOVE | SWP_NOSIZE;
                }
                if kind == SMALL && !maximised(h) {
                    p.cx = p.cx.min(800);
                }
                LRESULT(0)
            }
            WM_WINDOWPOSCHANGED if kind == STUBBORN && !maximised(h) => {
                let _ = unsafe { PostMessageW(Some(h), WM_SYSCOMMAND, WPARAM(SC_MAXIMIZE as usize), LPARAM(0)) };
                unsafe { DefWindowProcW(h, msg, wp, lp) }
            }
            _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
        }
    }

    /// Only after unseen_desk(): the window is shown.
    pub(crate) fn stand_in(at: Rect, maximise: bool, kind: isize) -> HWND {
        let class = WNDCLASSW { lpfnWndProc: Some(own_bar), lpszClassName: w!("MacIntoPcCapsTest"), ..Default::default() };
        unsafe {
            RegisterClassW(&class);
            let h = CreateWindowExW(WINDOW_EX_STYLE(0), class.lpszClassName, w!("Stand-in"), WS_OVERLAPPEDWINDOW, at.x, at.y, at.w, at.h, None, None, None, None)
                .expect("a window");
            let _ = ShowWindow(h, if maximise { SW_SHOWMAXIMIZED } else { SW_SHOWNOACTIVATE });
            SetWindowLongPtrW(h, GWLP_USERDATA, kind);
            assert!(IsWindowVisible(h).as_bool() && maximised(h) == maximise);
            h
        }
    }

    pub(crate) fn free_top() -> i32 {
        screen_of(HWND::default()).expect("a screen").1.y
    }

    /// Takes messages for a while, as a program does.
    pub(crate) fn pump(ms: u64) {
        let (until, mut m) = (Instant::now() + Duration::from_millis(ms), MSG::default());
        while Instant::now() < until {
            while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe { DispatchMessageW(&m) };
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub(crate) fn normal_of(h: HWND) -> Rect {
        normal_place(h).expect("a normal place")
    }

    /// Without its line, moved down when there is no room, large when it was maximised.
    fn dress(h: HWND) {
        let scale = unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(h) } as f32 / 96.0;
        let s = scene(h, scale, false).expect("a scene");
        match plan(&s, None) {
            Plan::Move { to, by, cut } => assert!(shift(h, to, by, cut)),
            Plan::Enlarge(to) => assert!(enlarge(h, to)),
            _ => {}
        }
        assert!(wear(h, &scene(h, scale, false).expect("a scene")));
    }

    /// Not a test by itself: the second process of two others. It says on a window when it begins and when it is ready.
    #[test]
    #[ignore]
    fn second_process_restores() {
        if let Ok(desk) = std::env::var("MAC_INTO_PC_TEST_DESK") {
            unseen_desk(Some(&desk));
            let tell = std::env::var("MAC_INTO_PC_TEST_TELL").ok().and_then(|h| h.parse().ok()).map(sys::hwnd);
            if let Some(h) = tell {
                write(h, STEP, 1);
            }
            restore();
            if let Some(h) = tell {
                write(h, STEP, 2);
            }
        }
    }
    const STEP: PCWSTR = w!("MacIntoPcTestStep");
    fn second_process(desk: &str, tell: Option<HWND>) -> std::process::Child {
        let mut c = std::process::Command::new(std::env::current_exe().expect("this program"));
        c.args(["--exact", "caps::tests::second_process_restores", "--ignored"]).env("MAC_INTO_PC_TEST_DESK", desk).stdout(std::process::Stdio::null());
        if let Some(h) = tell {
            c.env("MAC_INTO_PC_TEST_TELL", sys::raw(h).to_string());
        }
        c.spawn().expect("starts")
    }

    /// A program: a thread with windows of its own on the desktop of the test. It takes what it is told at once, but not while
    /// it hangs.
    struct Program { windows: Vec<HWND>, hangs: Arc<AtomicBool>, ends: Arc<AtomicBool>, turns: Arc<AtomicU32>, thread: Option<std::thread::JoinHandle<()>> }
    impl Program {
        fn start(desk: &str, windows: Vec<(Rect, bool)>) -> Program {
            let (hangs, ends) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
            let turns = Arc::new(AtomicU32::new(0));
            let (desk, hang, end, turn, (tell, told)) = (desk.to_string(), hangs.clone(), ends.clone(), turns.clone(), mpsc::channel());
            let thread = std::thread::spawn(move || {
                unseen_desk(Some(&desk));
                let _px = sys::PhysicalPixels::enter();
                let all: Vec<HWND> = windows.into_iter().map(|(at, large)| stand_in(at, large, FIRM)).collect();
                let _ = tell.send(all.iter().map(|h| sys::raw(*h)).collect::<Vec<_>>());
                let timer = unsafe { SetTimer(None, 0, 10, None) };
                let mut m = MSG::default();
                while !end.load(Ordering::SeqCst) && unsafe { GetMessageW(&mut m, None, 0, 0) }.as_bool() {
                    unsafe { DispatchMessageW(&m) };
                    turn.fetch_add(1, Ordering::SeqCst);
                    while hang.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                }
                let _ = unsafe { KillTimer(None, timer) };
                for h in all {
                    let _ = unsafe { DestroyWindow(h) };
                }
            });
            let windows = told.recv().expect("windows").into_iter().map(sys::hwnd).collect();
            Program { windows, hangs, ends, turns, thread: Some(thread) }
        }
        /// It does this within two seconds. On a busy PC its thread may get no time at all for longer than that: then the two
        /// seconds are not over before it has had its turns in them. It gets one every 10 to 16 ms.
        fn does(&self, ok: impl Fn() -> bool) -> bool {
            const TURNS: u32 = 100;
            let (begin, first) = (Instant::now(), self.turns.load(Ordering::SeqCst));
            loop {
                let had = self.turns.load(Ordering::SeqCst).wrapping_sub(first); // before the look: what it did in them is seen
                if ok() {
                    return true;
                }
                if (begin.elapsed() > Duration::from_secs(2) && had >= TURNS) || begin.elapsed() > Duration::from_secs(40) {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        /// Lets it do all it was told, whatever that was.
        fn catches_up(&self) {
            let first = self.turns.load(Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(200));
            assert!(self.does(|| self.turns.load(Ordering::SeqCst).wrapping_sub(first) >= 12), "the program of the test does not run");
        }
    }
    impl Drop for Program {
        fn drop(&mut self) {
            self.hangs.store(false, Ordering::SeqCst);
            self.ends.store(true, Ordering::SeqCst);
            let _ = self.thread.take().map(|t| t.join());
        }
    }

    fn within(ms: u64, ok: impl Fn() -> bool) -> bool {
        let begin = Instant::now();
        while !ok() {
            if begin.elapsed() > Duration::from_millis(ms) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        true
    }
    /// How often the long tests do their work. More with MAC_INTO_PC_ROUNDS.
    fn rounds(usual: usize) -> usize {
        std::env::var("MAC_INTO_PC_ROUNDS").ok().and_then(|n| n.parse().ok()).unwrap_or(usual)
    }
    /// Each right behind the one before. (To put one on top of the windows of other programs is refused here.)
    fn in_this_order(all: &[HWND], order: &[usize]) {
        for two in order.windows(2) {
            let _ = unsafe { SetWindowPos(all[two[1]], Some(all[two[0]]), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        }
    }

    #[test]
    fn the_order_of_all_windows_is_as_before_when_it_is_switched_off() {
        let desk = unseen_desk(None);
        let _px = sys::PhysicalPixels::enter();
        let place = |n: i32| Rect { x: 150 + 40 * n, y: 300 + 20 * n, w: 900, h: 400 };
        let mut wrong = Vec::new();
        for large in 2..=4usize {
            // The large ones belong to two or three programs, or to four. Ordinary windows of theirs lie between them.
            let mut programs: Vec<Program> = (0..large.min(3)).map(|n| Program::start(&desk, vec![(place(n as i32), true), (place(4 + n as i32), false)])).collect();
            programs.push(Program::start(&desk, (0..3 + (large == 4) as i32).map(|n| (place(n), n == 3)).collect()));
            let all: Vec<HWND> = (0..4).flat_map(|n| programs.iter().filter_map(move |p| p.windows.get(n).copied())).collect();
            let big: Vec<HWND> = all.iter().copied().filter(|h| maximised(*h)).collect();
            assert_eq!(big.len(), large);
            let order = || -> Vec<usize> { windows_list::top_level().into_iter().filter_map(|w| all.iter().position(|h| *h == w)).collect() };
            for round in 0..rounds(6) {
                big.iter().for_each(|h| dress(*h));
                assert!(within(2000, || big.iter().all(|h| !maximised(*h))));
                std::thread::sleep(Duration::from_millis(60));
                // Every time another one is in front.
                let before: Vec<usize> = (0..all.len()).map(|n| (n + round) % all.len()).collect();
                in_this_order(&all, &before);
                assert_eq!(order(), before);
                let hung = &programs[round % large.min(3)].hangs;
                if round % 2 == 1 {
                    hung.store(true, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(20));
                }
                let begin = Instant::now();
                restore();
                assert!(begin.elapsed() < Duration::from_millis(1200), "{:?}", begin.elapsed());
                hung.store(false, Ordering::SeqCst);
                assert!(within(2000, || big.iter().all(|h| maximised(*h) && !zoomed(sys::raw(*h)))));
                std::thread::sleep(Duration::from_millis(60));
                if order() != before {
                    wrong.push(format!("{large} large, round {round}: {before:?} -> {:?}", order()));
                }
            }
        }
        assert!(wrong.is_empty(), "{} rounds: {wrong:#?}", wrong.len());
    }

    /// As Chrome does when the bars of a Mac_into_pc that was ended are gone: it takes its invisible border back into the screen.
    #[test]
    fn a_window_that_is_back_already_does_not_go_up_a_second_time() {
        unseen_desk(None);
        let _px = sys::PhysicalPixels::enter();
        let h = stand_in(Rect { x: 300, y: free_top(), w: 900, h: 400 }, false, PLAIN);
        let before = rect_of(h).expect("a place");
        dress(h);
        pump(200);
        assert!(mark_of(h).is_some_and(|m| m.by > 0) && rect_of(h) != Some(before));
        // A process put it back and was ended before it took the mark off.
        put(h, before);
        pump(200);
        assert!(rect_of(h) == Some(before) && mark_of(h).is_some());
        restore();
        pump(200);
        assert_eq!((rect_of(h), mark_of(h)), (Some(before), None));
        let _ = unsafe { DestroyWindow(h) };
    }

    #[test]
    fn after_a_crash_a_window_that_fitted_itself_into_the_screen_is_put_back_too() {
        let desk = unseen_desk(None);
        let _px = sys::PhysicalPixels::enter();
        let top = screen_of(HWND::default()).expect("a screen").1.y;
        let small = Rect { x: 300, y: 260, w: 900, h: 400 };
        let program = Program::start(&desk, vec![(small, true), (Rect { y: top, ..small }, false), (small, true), (small, true), (Rect { y: top, ..small }, false), (small, true), (small, true), (Rect { y: top, ..small }, false)]);
        let all = program.windows.clone();
        let state = |h: HWND| (rect_of(h), maximised(h), placement(h).map(|p| p.0));
        let before: Vec<_> = all.iter().map(|h| state(*h)).collect();
        all.iter().for_each(|h| dress(*h));
        assert!(program.does(|| all.iter().zip(&before).all(|(h, b)| state(*h) != *b)), "all have a strip");
        let to = |h: HWND, x: i32, y: i32, w: i32| {
            let r = rect_of(h).expect("a place");
            let new = Rect { x: r.x + x, y: r.y + y, w: r.w + w, h: r.h };
            put(h, new);
            assert!(program.does(|| rect_of(h) == Some(new)));
        };
        to(all[0], 9, -9, -18);
        to(all[1], 9, -9, 0);
        to(all[2], 60, 0, -120); // this one was moved by somebody
        let moved = rect_of(all[2]);
        // The taskbar was back before this one was looked at: up, and less high. And one that was made half as high by somebody.
        for (h, up, less) in [(all[5], 81, 72), (all[6], 0, 400)] {
            let r = rect_of(h).expect("a place");
            let new = Rect { x: r.x + 9, y: r.y - up, w: r.w - 18, h: r.h - less };
            put(h, new);
            assert!(program.does(|| rect_of(h) == Some(new)));
        }
        let half = rect_of(all[6]);
        // Windows has moved this one straight up, by the bar that has gone. It goes up by its strip as well.
        let r = rect_of(all[7]).expect("a place");
        put(all[7], Rect { y: r.y - 51, ..r });
        assert!(program.does(|| rect_of(all[7]) == Some(Rect { y: r.y - 51, ..r })));
        // Two are minimised, and Windows counts their places higher by the bar that has gone.
        for h in [all[3], all[4]] {
            let _ = unsafe { ShowWindowAsync(h, SW_SHOWMINNOACTIVE) };
            assert!(program.does(|| unsafe { IsIconic(h) }.as_bool()));
            let r = placement(h).expect("a place").0;
            let up = counted_by_windows(h, Rect { y: r.y - 51, ..r });
            let p = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                showCmd: SW_SHOWMINNOACTIVE.0 as u32,
                rcNormalPosition: RECT { left: up.x, top: up.y, right: up.x + up.w, bottom: up.y + up.h },
                ..Default::default()
            };
            unsafe { SetWindowPlacement(h, &p) }.expect("told");
            assert!(program.does(|| placement(h).is_some_and(|(now, _)| now.y == r.y - 51)));
        }
        restore();
        for n in [3, 4] {
            assert!(program.does(|| placement(all[n]).map(|p| p.0) == before[n].2), "minimised {n}: {:?} {:?}", placement(all[n]), before[n]);
            assert!(unsafe { IsIconic(all[n]) }.as_bool(), "it stays down");
            let _ = unsafe { ShowWindowAsync(all[n], SW_RESTORE) };
            assert!(program.does(|| state(all[n]) == before[n]), "opened again {n}: {:?} {:?}", state(all[n]), before[n]);
        }
        assert!(program.does(|| (0..2).all(|n| state(all[n]) == before[n])), "{:?} {:?}", state(all[0]), state(all[1]));
        assert!(program.does(|| state(all[5]) == before[5]), "after the taskbar: {:?} {:?}", state(all[5]), before[5]);
        assert_eq!((rect_of(all[2]), maximised(all[2])), (moved, false));
        assert_eq!((rect_of(all[6]), maximised(all[6])), (half, false));
        let above = before[7].0.map(|r| Rect { y: r.y - 51, ..r });
        assert!(program.does(|| rect_of(all[7]) == above), "pushed up: {:?} {above:?}", rect_of(all[7]));
        assert!(all.iter().all(|h| read(*h, MARK) == 0 && read(*h, ZOOM) == 0));
        // Once more changes nothing, also not the place of one that is maximised.
        let mut order = Order::now();
        place(all[0], SW_SHOWMAXIMIZED, Default::default(), counted_by_windows(all[0], small), &mut order);
        restore();
        program.catches_up();
        assert!((0..2).all(|n| state(all[n]) == before[n]), "{:?} {:?}", state(all[0]), state(all[1]));
    }

    /// It was told to become large and is busy: it still says that it is maximised when all is put back. Then it does one after the other.
    #[test]
    fn a_busy_program_ends_maximised_too() {
        for (crash, times) in [(false, 1), (true, 1), (true, 2)] {
            let desk = unseen_desk(None);
            let _px = sys::PhysicalPixels::enter();
            let program = Program::start(&desk, vec![(Rect { x: 300, y: 260, w: 900, h: 400 }, true)]);
            let h = program.windows[0];
            let state = || (rect_of(h), maximised(h), placement(h).map(|p| p.0));
            let before = state();
            let scale = unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(h) } as f32 / 96.0;
            let to = large_place(&scene(h, scale, false).expect("a scene"));
            program.hangs.store(true, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(60));
            assert!(enlarge(h, to) && maximised(h) && zoomed(sys::raw(h)), "not taken yet");
            for _ in 0..times {
                if crash { restore() } else { undo_all(vec![h]) }
            }
            program.hangs.store(false, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(200));
            assert!(within(2000, || state() == before), "crash {crash}, {times} times: {before:?} -> {:?}", state());
        }
    }

    #[test]
    fn a_second_restore_finishes_what_a_killed_one_has_left() {
        let desk = unseen_desk(None);
        let _px = sys::PhysicalPixels::enter();
        let place = |n: i32| Rect { x: 150 + 30 * n, y: 200 + 20 * n, w: 900, h: 400 };
        let top = screen_of(HWND::default()).expect("a screen").1.y;
        let programs: Vec<Program> = (0..2).map(|p| Program::start(&desk, (0..6).map(|n| (if n == 5 { Rect { y: top, ..place(p) } } else { place(2 * n + p) }, n < 5)).collect())).collect();
        let all: Vec<HWND> = programs.iter().flat_map(|p| p.windows.clone()).collect();
        let state = |h: HWND| (rect_of(h), maximised(h), placement(h).map(|p| p.0));
        let before: Vec<_> = all.iter().map(|h| state(*h)).collect();
        let back = || all.iter().zip(&before).all(|(h, b)| state(*h) == *b);
        // Many windows without any size lie above one of them. To look through these takes a moment, and in it the kill comes.
        let tiny: Vec<HWND> = (0..300)
            .map(|_| unsafe { CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), w!(""), WS_POPUP | WS_VISIBLE, 0, 0, 0, 0, None, None, None, None) }.expect("a window"))
            .collect();
        let big: Vec<HWND> = all.iter().copied().filter(|h| maximised(*h)).collect();
        let on = |slow: HWND| {
            let row: Vec<HWND> = tiny.iter().copied().chain([slow]).collect();
            in_this_order(&row, &(0..row.len()).collect::<Vec<_>>());
            all.iter().for_each(|h| dress(*h));
            assert!(within(3000, || all.iter().zip(&before).all(|(h, b)| state(*h) != *b)), "all have a strip");
        };
        let tell = all[0];
        let begun = |step: u64| {
            let begin = Instant::now();
            while read(tell, STEP) < step && begin.elapsed() < Duration::from_secs(10) {
                std::hint::spin_loop();
            }
        };
        // How long the marks are there when nobody ends it.
        on(big[0]);
        write(tell, STEP, 0);
        let mut child = second_process(&desk, Some(tell));
        begun(1);
        let begin = Instant::now();
        while all.iter().any(|h| read(*h, MARK) != 0) && begin.elapsed() < Duration::from_secs(5) {
            std::hint::spin_loop();
        }
        let whole = begin.elapsed();
        assert!(child.wait().is_ok_and(|s| s.success()) && within(2000, back));
        let (kills, mut half, mut lost) = (rounds(16), 0, Vec::new());
        for n in 0..kills {
            let slow = big[n / 2 % big.len()];
            on(slow);
            write(tell, STEP, 0);
            let mut child = second_process(&desk, Some(tell));
            begun(1);
            // At any moment, and every second time just when the earlier place of that window is taken off.
            let (begin, wait) = (Instant::now(), whole.mul_f32((n as f32 + 0.5) / kills as f32));
            while if n % 2 == 0 { begin.elapsed() < wait } else { read(slow, ZOOM) != 0 && begin.elapsed() < Duration::from_secs(2) } {
                std::hint::spin_loop();
            }
            let _ = child.kill();
            let _ = child.wait();
            let left = all.iter().filter(|h| read(**h, MARK) != 0).count();
            half += (left > 0 && left < all.len()) as usize;
            restore();
            if !within(1500, back) {
                for (i, (h, b)) in all.iter().zip(&before).enumerate().filter(|(_, (h, b))| state(**h) != **b) {
                    lost.push(format!("kill {n}, window {i}: {b:?} -> {:?}", state(*h)));
                    let normal = counted_by_windows(*h, b.2.expect("a normal place"));
                    place_for_the_next_round(*h, b.1, normal);
                }
            }
            for h in all.iter().filter(|h| [MARK, ZOOM, AT].into_iter().any(|what| read(**h, what) != 0)) {
                lost.push(format!("kill {n}: a mark is left on {h:?}"));
                [MARK, ZOOM, AT].into_iter().for_each(|what| wipe(*h, what));
            }
        }
        for h in tiny {
            let _ = unsafe { DestroyWindow(h) };
        }
        println!("{kills} kills within {whole:?}, {half} of them in the middle");
        assert!(half > 0 && lost.is_empty(), "{half} in the middle, {} lost: {lost:#?}", lost.len());
    }
    fn place_for_the_next_round(h: HWND, large: bool, r: Rect) {
        let show = if large { SW_SHOWMAXIMIZED } else { SW_SHOWNOACTIVATE };
        let p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, showCmd: show.0 as u32, rcNormalPosition: RECT { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h }, ..Default::default() };
        let _ = unsafe { SetWindowPlacement(h, &p) };
    }

    #[test]
    fn another_process_puts_marked_windows_back_and_no_others() {
        let desk = unseen_desk(None);
        let _px = sys::PhysicalPixels::enter();
        let top = screen_of(HWND::default()).expect("a screen").1.y;
        let place = Rect { x: 200, y: top, w: 900, h: 400 };
        let (normal, other) = (stand_in(place, false, PLAIN), stand_in(place, false, PLAIN));
        let (big, away) = (stand_in(place, true, FIRM), stand_in(place, false, PLAIN));
        let all = [normal, other, big, away];
        let (before, was) = (all.map(|h| rect_of(h).expect("a place")), normal_of(big));
        [normal, big, away].into_iter().for_each(dress);
        assert!(rect_of(normal).is_some_and(|r| r.y > before[0].y) && !maximised(big) && zoomed(sys::raw(big)));
        // This one was moved by its user since then.
        let _ = unsafe { SetWindowPos(away, None, 333, 444, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
        println!("line without colour: {:x?}, taken {}", dwm::<u32>(normal, DWMWA_BORDER_COLOR), no_edge(normal));

        let mut child = second_process(&desk, None);
        while child.try_wait().expect("runs").is_none() {
            pump(20);
        }
        pump(200);
        let after = all.map(|h| rect_of(h).expect("a place"));
        assert_eq!(after[..3], before[..3]);
        assert!(maximised(big) && !zoomed(sys::raw(big)) && normal_of(big) == was, "really maximised, with its earlier place");
        assert_eq!((after[3].x, after[3].y), (333, 444), "left where its user put it");
        assert!(all.into_iter().all(|h| mark_of(h).is_none()));
        // Some Windows do tell the colour of the line.
        let line = dwm::<u32>(normal, DWMWA_BORDER_COLOR);
        println!("line afterwards: {line:x?}");
        assert!(line.is_none_or(|l| l == DEFAULT));
        assert_eq!((edge_back(None), edge_back(Some(true)), edge_back(Some(false))), (DEFAULT, 0x524a4a, 0xc4bebe));
        for h in all {
            let _ = unsafe { DestroyWindow(h) };
        }
        undo(normal); // gone: no harm
    }

    #[test]
    fn a_program_that_cannot_be_moved_while_maximised_becomes_large_and_goes_back() {
        unseen_desk(None);
        let _px = sys::PhysicalPixels::enter();
        let h = stand_in(Rect { x: 200, y: 300, w: 900, h: 400 }, true, FIRM);
        let (before, was) = (rect_of(h).expect("a place"), normal_of(h));
        let _ = unsafe { SetWindowPos(h, None, before.x, before.y + 40, before.w, before.h - 40, SWP_NOZORDER | SWP_NOACTIVATE) };
        assert_eq!(rect_of(h), Some(before), "as measured on a real one");
        let scale = unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(h) } as f32 / 96.0;
        let now = || scene(h, scale, false).expect("a scene");
        dress(h);
        // Its invisible edge was only guessed while it was maximised.
        if let Plan::Enlarge(to) = plan(&now(), Some(Large::ask(None, large_place(&maximised_at(now().work, scale))))) {
            assert!(enlarge(h, to));
        }
        let s = now();
        assert!(!s.zoomed && s.seen.x == s.work.x && s.seen.w == s.work.w && s.seen.y + s.seen.h == s.work.y + s.work.h, "{s:?}");
        assert!(s.seen.y > s.work.y && zoomed(sys::raw(h)));
        assert!(go_home(h));
        assert!(!maximised(h) && normal_of(h) == was && !zoomed(sys::raw(h)));
        undo(h);
        let _ = unsafe { DestroyWindow(h) };
    }

    #[test]
    fn a_program_that_answers_late_or_never_does_not_hold_us() {
        for late in [true, false] {
            let ((tx, rx), (done, end)) = (mpsc::channel(), mpsc::channel::<()>());
            let owner = std::thread::spawn(move || {
                let desk = unseen_desk(None);
                let _px = sys::PhysicalPixels::enter();
                let h = stand_in(Rect { x: 200, y: 0, w: 900, h: 400 }, true, LATE);
                let _ = tx.send((sys::raw(h), desk));
                while end.try_recv() == Err(mpsc::TryRecvError::Empty) {
                    if late {
                        pump(1);
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                let _ = unsafe { DestroyWindow(h) };
            });
            let (h, desk) = rx.recv().expect("the other thread runs");
            unseen_desk(Some(&desk));
            let _px = sys::PhysicalPixels::enter();
            let h = sys::hwnd(h);
            let begin = Instant::now();
            dress(h);
            let _ = (may_have(h, true, true, 1.0), measured(sys::raw(h)));
            undo(h);
            assert!(begin.elapsed() < Duration::from_millis(250), "late {late}: {:?}", begin.elapsed());
            assert!(mark_of(h).is_none() && !zoomed(sys::raw(h)));
            // Somebody who waits for it waits only so long.
            dress(h);
            let begin = Instant::now();
            home(sys::raw(h));
            assert!(begin.elapsed() < Duration::from_millis(600), "late {late}: {:?}", begin.elapsed());
            undo(h);
            let _ = done.send(());
            assert!(owner.join().is_ok());
        }
    }
}
