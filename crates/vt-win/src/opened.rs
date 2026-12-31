//! Some apps open in full size: the first window of such a program is maximised when it is in front for the first time. From then on its size
//! is the matter of the user: nothing here ever looks at that window again. Dialogs, further windows of the same program, windows of a fixed
//! size, small ones that float above all others and all that was open before stay as they are.
use crate::{frames, sys, windows_list, Rect, WindowInfo};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetGUIThreadInfo, GetWindowLongPtrW, GetWindowRect, SendMessageTimeoutW, ShowWindowAsync, GUITHREADINFO, GUI_INMOVESIZE, GWL_EXSTYLE, GWL_STYLE,
    SMTO_ABORTIFHUNG, SW_MAXIMIZE, WM_NULL, WS_EX_TOPMOST, WS_MAXIMIZEBOX, WS_THICKFRAME,
};

/// From the watcher: a window was seen for the first time, another one is in front.
enum Word { Came(i64), Front }
/// The way to the thread, which is there only as long as this is on.
static TELL: Mutex<Option<Sender<Word>>> = Mutex::new(None);

/// Says of an app whether it is one of them. Without an answer none is.
type Which = Box<dyn Fn(&WindowInfo) -> bool + Send + Sync>;
static WHICH: OnceLock<Which> = OnceLock::new();
/// Once, at the start. It is asked on the thread of this file.
pub fn only(which: impl Fn(&WindowInfo) -> bool + Send + Sync + 'static) { let _ = WHICH.set(Box::new(which)); }

/// May be called again and again. It hears of new windows only while a `watch::Watcher` runs.
pub fn set(on: bool) {
    let mut tell = TELL.lock().unwrap_or_else(PoisonError::into_inner);
    if on == tell.is_some() { return; }
    *tell = None; // with its channel the thread ends
    if on {
        let (tx, rx) = channel();
        if std::thread::Builder::new().name("mac_into_pc opened".into()).spawn(move || run(&rx)).is_ok() { *tell = Some(tx); }
    }
}
pub(crate) fn came(h: HWND) { say(Word::Came(sys::raw(h))); }
pub(crate) fn front() { say(Word::Front); }
fn say(w: Word) {
    let mut tell = TELL.lock().unwrap_or_else(PoisonError::into_inner);
    if tell.as_ref().is_some_and(|t| t.send(w).is_err()) { *tell = None; } // the next `set` starts it again
}

/// So long a window may stay behind others after it opened. Then it is no longer about opening.
const PATIENCE: Duration = Duration::from_secs(60);
/// Nothing is in front: after this moment that is not only the change from one window to the next.
const NOBODY: Duration = Duration::from_millis(300);
/// After this time a window of which Windows does not say to which app it belongs stays as it is.
const UNKNOWN: Duration = Duration::from_secs(5);
const LOOK: Duration = Duration::from_millis(50);
const CHECK: Duration = Duration::from_millis(150);
/// A program that sets its own size right after it opened is told once more. After so many checks at which it answers and is still small.
const CALM: u8 = 3;
const TIMES: u8 = 2;
const CHECKS: u8 = 100;

/// known: it is one of the apps that open large.
struct New { h: i64, known: bool, from: Instant, due: Option<Instant>, times: u8, checks: u8, calm: u8 }
/// What can be seen of it at a step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Seen {
    /// It is large, by whomever.
    large: bool,
    /// It can be made large at this moment: it is on the screen.
    ready: bool,
    /// It is in front; nothing is.
    front: bool, nobody: bool,
    /// The user drags it. It answers.
    held: bool, answers: bool,
}
#[derive(Debug, PartialEq)]
enum Next { Wait, Enlarge, Done }
impl New {
    fn at(h: i64, now: Instant) -> New { New { h, known: false, from: now, due: Some(now + NOBODY), times: 0, checks: 0, calm: 0 } }
    fn step(&mut self, s: Seen, now: Instant) -> Next {
        if s.large || (self.times > 0 && s.held) { return Next::Done; }
        if self.times == 0 {
            if now.duration_since(self.from) > PATIENCE { return Next::Done; }
            let turn = s.front || (s.nobody && now.duration_since(self.from) >= NOBODY);
            // Behind another one it waits for the word that the front has changed.
            self.due = if turn { Some(now + LOOK) } else { Some(self.from + NOBODY).filter(|t| *t > now) };
            return if turn && s.ready && !s.held { self.enlarge(now) } else { Next::Wait };
        }
        if self.due.is_some_and(|t| t > now) { return Next::Wait; }
        (self.due, self.checks) = (Some(now + CHECK), self.checks + 1);
        // One that is still busy with its start has not even heard of it yet. A second word would only come on top.
        self.calm = if s.answers { self.calm + 1 } else { 0 };
        if self.checks >= CHECKS || (self.calm >= CALM && self.times >= TIMES) { return Next::Done; }
        if self.calm >= CALM { self.enlarge(now) } else { Next::Wait }
    }
    fn enlarge(&mut self, now: Instant) -> Next {
        (self.times, self.calm, self.due) = (self.times + 1, 0, Some(now + CHECK));
        Next::Enlarge
    }
}

fn run(words: &Receiver<Word>) {
    let _px = sys::PhysicalPixels::enter();
    let mut all: Vec<New> = vec![];
    loop {
        let word = match all.iter().filter_map(|n| n.due).min() {
            Some(t) => words.recv_timeout(t.saturating_duration_since(Instant::now())),
            None => words.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match word {
            Err(RecvTimeoutError::Disconnected) => return,
            Ok(Word::Came(h)) if first(sys::hwnd(h)) => all.push(New::at(h, Instant::now())),
            _ => {}
        }
        all.retain_mut(|n| {
            let h = sys::hwnd(n.h);
            if !sys::is_window(h) { return false; }
            if !n.known {
                match wanted(h) { Some(true) => n.known = true, None if n.from.elapsed() < UNKNOWN => {} _ => return false }
            }
            let mut seen = look(h, n.times > 0);
            seen.ready &= n.known;
            match n.step(seen, Instant::now()) {
                Next::Wait => true,
                Next::Enlarge => unsafe { let _ = ShowWindowAsync(h, SW_MAXIMIZE); true },
                Next::Done => false,
            }
        });
    }
}

/// None: the frame of a Store app is there before the app in it is known.
fn wanted(h: HWND) -> Option<bool> {
    let w = windows_list::describe(h, None);
    if w.exe.is_empty() && w.aumid.is_empty() { return None; }
    Some(WHICH.get().is_some_and(|which| which(&w)))
}
/// A film in a corner of the screen, a small player: they are to be seen beside other windows.
fn floats(h: HWND) -> bool {
    let style = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32;
    style & WS_EX_TOPMOST.0 != 0
}
/// A window that the user may make larger or smaller.
fn resizable(h: HWND) -> bool {
    let both = WS_THICKFRAME.0 | WS_MAXIMIZEBOX.0;
    let style = unsafe { GetWindowLongPtrW(h, GWL_STYLE) } as u32;
    style & both == both
}
/// No other window of this program is open. A picture at the start and other windows of a fixed size do not count.
fn first(h: HWND) -> bool {
    if !resizable(h) || floats(h) || !windows_list::is_app_kind(h) { return false; }
    let me = windows_list::program_of(h);
    !windows_list::top_level().into_iter().any(|o| o != h && resizable(o) && windows_list::is_app_window(o) && windows_list::program_of(o) == me)
}
fn look(h: HWND, told: bool) -> Seen {
    let front = unsafe { GetForegroundWindow() };
    Seen {
        large: large(h), ready: windows_list::on_screen(h), front: front == h, nobody: front.is_invalid(), held: held(h),
        answers: told && unsafe { SendMessageTimeoutW(h, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 100, None) }.0 != 0,
    }
}
fn held(h: HWND) -> bool {
    let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    unsafe { GetGUIThreadInfo(sys::window_ids(h).1, &mut g) }.is_ok() && g.flags.contains(GUI_INMOVESIZE)
}
fn large(h: HWND) -> bool {
    if windows_list::fills(h) || frames::fills_screen(h) { return true; }
    let mut r = RECT::default();
    let Some((_, work)) = sys::monitor_rects(sys::monitor_of(h)).filter(|_| unsafe { GetWindowRect(h, &mut r) }.is_ok()) else { return false };
    let rect = |r: RECT| Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top };
    full(rect(r), rect(work), unsafe { GetDpiForWindow(h) }.max(96) as f32 / 96.0)
}
/// It fills the room without being maximised: its program was closed while it was large under a strip of `caps` and has kept that place.
fn full(w: Rect, room: Rect, scale: f32) -> bool {
    let (near, strip) = ((8.0 * scale) as i32, (48.0 * scale) as i32);
    w.x <= room.x + near && w.x + w.w >= room.x + room.w - near && w.y <= room.y + strip && w.y + w.h >= room.y + room.h - near
}

#[cfg(test)]
mod tests {
    use super::*;
    const SMALL: Seen = Seen { large: false, ready: true, front: false, nobody: false, held: false, answers: false };
    const IN_FRONT: Seen = Seen { front: true, ..SMALL };
    const TOLD: Seen = Seen { answers: true, ..IN_FRONT };
    fn at(n: &New, ms: u64) -> Instant { n.from + Duration::from_millis(ms) }
    fn new() -> New { New::at(7, Instant::now()) }

    #[test]
    fn it_grows_once_when_it_is_in_front_and_is_then_left_alone() {
        let mut n = new();
        assert_eq!(n.step(IN_FRONT, at(&n, 0)), Next::Enlarge, "at once");
        assert_eq!(n.step(TOLD, at(&n, 20)), Next::Wait, "another window has sent a word");
        assert_eq!(n.step(Seen { large: true, ..TOLD }, at(&n, 150)), Next::Done);
        let mut n = new();
        assert_eq!(n.step(Seen { large: true, ..IN_FRONT }, at(&n, 0)), Next::Done, "it opened large");
    }

    #[test]
    fn behind_others_it_waits_for_its_turn_but_not_for_ever() {
        let mut n = new();
        assert_eq!((n.step(SMALL, at(&n, 0)), n.due), (Next::Wait, Some(at(&n, 300))));
        assert_eq!((n.step(SMALL, at(&n, 300)), n.due), (Next::Wait, None), "nothing is read while it lies there");
        assert_eq!(n.step(IN_FRONT, at(&n, 20_000)), Next::Enlarge);
        let mut n = new();
        assert_eq!(n.step(IN_FRONT, at(&n, 61_000)), Next::Done);
        // Not on the screen yet: a Store app comes to the front before it is seen.
        let mut n = new();
        assert_eq!((n.step(Seen { ready: false, ..IN_FRONT }, at(&n, 0)), n.due), (Next::Wait, Some(at(&n, 50))));
        assert_eq!(n.step(IN_FRONT, at(&n, 50)), Next::Enlarge);
    }

    #[test]
    fn with_nothing_in_front_a_moment_passes_first() {
        let mut n = new();
        let nobody = Seen { nobody: true, ..SMALL };
        assert_eq!(n.step(nobody, at(&n, 0)), Next::Wait);
        assert_eq!(n.step(nobody, at(&n, 300)), Next::Enlarge);
    }

    #[test]
    fn a_program_that_sets_its_own_size_is_told_once_more_and_a_busy_one_is_not_pressed() {
        let mut n = new();
        let steps = |n: &mut New, s: Seen, from: u64, many: u64| (0..many).map(|i| n.step(s, at(n, from + i * 150))).collect::<Vec<_>>();
        assert_eq!(n.step(IN_FRONT, at(&n, 0)), Next::Enlarge);
        assert!(steps(&mut n, IN_FRONT, 150, 20).iter().all(|s| *s == Next::Wait), "it does not answer yet");
        assert_eq!(steps(&mut n, TOLD, 3150, 3), [Next::Wait, Next::Wait, Next::Enlarge]);
        assert_eq!(steps(&mut n, TOLD, 3600, 3), [Next::Wait, Next::Wait, Next::Done], "it does not want to");
        let mut n = new();
        n.step(IN_FRONT, at(&n, 0));
        assert_eq!(steps(&mut n, IN_FRONT, 150, 100).last(), Some(&Next::Done), "it hangs");
    }

    #[test]
    fn the_hand_of_the_user_comes_first() {
        let mut n = new();
        assert_eq!(n.step(Seen { held: true, ..IN_FRONT }, at(&n, 0)), Next::Wait);
        assert_eq!(n.step(IN_FRONT, at(&n, 50)), Next::Enlarge);
        assert_eq!(n.step(Seen { held: true, ..TOLD }, at(&n, 60)), Next::Done);
    }

    #[test]
    fn a_window_that_fills_the_room_is_large_already() {
        let (room, r) = (Rect { x: 0, y: 51, w: 2560, h: 1549 }, |x, y, w, h| Rect { x, y, w, h });
        assert!(full(r(-11, 93, 2582, 1518), room, 1.5) && full(r(0, 51, 2560, 1549), room, 1.5));
        assert!(!full(r(-11, 93, 2582, 1300), room, 1.5) && !full(r(200, 93, 2360, 1518), room, 1.5) && !full(r(0, 300, 2560, 1300), room, 1.5));
    }

    #[test]
    fn it_can_be_switched_on_and_off_again_and_again() {
        for on in [true, true, false, false, true, false] { set(on); assert_eq!(TELL.lock().unwrap().is_some(), on); }
        front();
    }
}
