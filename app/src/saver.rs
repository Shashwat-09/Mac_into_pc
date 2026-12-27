//! The screen with the big clock: comes after some minutes without input or from the menu, goes with the first key or movement.
//!
//! It is a picture, NOT a lock. Without `saver_lock` anyone who touches the mouse is on the desktop. With it Windows itself locks
//! the PC the moment the picture ends, and the picture stays until Windows says so. Even then the lock only comes at that moment:
//! if Mac_into_pc is ended or crashes while the picture is up, the desktop is open. Who needs protection needs the lock of Windows.
//!
//! WAYS OUT. Nobody may ever be left before a covered screen.
//!
//! What everything rests on: the engine, one thread that decides alone. It never waits long for anybody: the thread of our windows
//! is only sent requests, other programs are spoken to on threads beside it (200 ms at most), and what plays or is locked is asked
//! on a side thread, whose silence never keeps the picture up. A crash in one turn costs that turn.
//!
//! What makes the engine end it:
//! 1. The page sees the input and calls `saver_end`; the black windows on the other monitors do the same. Needs a page that works.
//! 2. The engine asks Windows for the last input four times a second. Input that the page did not answer within a second ends it.
//!    Needs neither the page nor the focus.
//! 3. Another program in front, the lock screen, Ctrl+Alt+Del, UAC, sleep, waking up, `saver_minutes` set to 0 and Alt+F4 end it.
//!    The lock and sleep are told by the thread of our windows; if that hangs, the engine sees them itself a moment later.
//!
//! What the engine does then:
//! 4. The window was only shown after its page had called `saver_state`; one that did not within 8 s is never seen at all. It is
//!    see-through: where the page paints nothing there is the desktop, not black.
//! 5. With `saver_lock` the picture stays until the PC is locked, 2 s at most, also for Alt+F4 and when Mac_into_pc is closed. If
//!    Windows refuses, it goes all the same and the menu bar says that the PC is not locked. Only while Ctrl+Alt+Del or UAC has a
//!    screen of its own it stays longer behind that, 60 s at most: the user does not see it, and the lock is asked for again.
//! 6. The window is destroyed, not hidden. That needs the thread of our windows, so it is looked after: still on the screen, it is
//!    hidden and destroyed again every second, and after 8 s (3 s when Mac_into_pc is closing) Mac_into_pc ends itself. Windows then takes
//!    every window away. This is the last way out, and it needs nobody but the engine.
//! 7. The black windows live on a thread of their own and look every second whether they are still wanted.
//!
//! THE LOCK SCREEN is the same window with other rules: it never just ends, see saver/machine/lock.rs. All of the above is about the
//! screen saver.
use crate::{background::guard, commands::run, lockscreen, state::{self, lock, log, AppState}, windows_ui};
use machine::{Do, Event, Machine, Seen};
use serde::Serialize;
use serde_json::Value;
use std::{
    path::Path,
    sync::{atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst}, mpsc::{channel, Receiver, RecvTimeoutError, Sender}, Mutex},
    time::{Duration, Instant},
};
use tauri::{webview::NewWindowResponse, AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use vt_system::{hello::{self, Reply}, idle::{self, Plays}};
use vt_win::Rect;
use windows::core::{w, Interface, BOOL, HSTRING, PCWSTR, PWSTR};
use windows::Storage::{FileAccessMode, StorageFile, Streams::{DataWriter, IRandomAccessStream, InMemoryRandomAccessStream}};
use windows::System::UserProfile::LockScreen;
use windows::Win32::Foundation::{E_ACCESSDENIED, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetStockObject, BLACK_BRUSH, HBRUSH, HDC, HMONITOR};
use windows::Win32::Security::Authentication::Identity::{GetUserNameExW, NameDisplay};
use windows::Win32::System::Power::{RegisterSuspendResumeNotification, UnregisterSuspendResumeNotification, HPOWERNOTIFY};
use windows::Win32::System::Registry::{RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_ANY, RRF_RT_REG_DWORD};
use windows::Win32::System::RemoteDesktop::{WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::System::WindowsProgramming::GetUserNameW;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    AnimateWindow, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowLongPtrW,
    GetWindowThreadProcessId, IsHungAppWindow, IsWindow, IsWindowVisible, PostThreadMessageW, RegisterClassW, SetCursor, SetForegroundWindow, SetTimer,
    SetWindowLongPtrW, SetWindowPos, ShowWindowAsync, AW_BLEND, AW_HIDE, DEVICE_NOTIFY_WINDOW_HANDLE, GWL_EXSTYLE, HWND_TOPMOST, MA_NOACTIVATE, MSG,
    PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PBT_APMSUSPEND, STYLESTRUCT, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE,
    WM_DISPLAYCHANGE, WM_LBUTTONDOWN, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCDESTROY, WM_POWERBROADCAST, WM_QUERYENDSESSION, WM_QUIT, WM_RBUTTONDOWN, WM_SETCURSOR,
    WM_STYLECHANGING, WM_TIMER, WM_WTSSESSION_CHANGE, WNDCLASSW, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WTS_CONSOLE_DISCONNECT, WTS_REMOTE_DISCONNECT, WTS_SESSION_LOCK, WTS_SESSION_LOGOFF,
};

const SAVER: &str = "saver";
const NOT_OPENED: &str = "The screen with the clock did not open. Try again.";
const NOT_LOCKED: &str = "Windows did not lock the PC.";
const NEVER_LOCKS: &str = "A rule of Windows on this PC does not allow locking it.";
/// The style sheet of a script, so the content policy of the page has no say. The page cannot forget it either.
const NO_POINTER: &str = "{const s=new CSSStyleSheet();s.replaceSync('*{cursor:none!important}');document.adoptedStyleSheets=[...document.adoptedStyleSheets,s]}";

/// All timing and every way out, without a single call into Windows. Times are in milliseconds of `idle::now`.
mod machine {
    /// The lock screen: what is different when this is no screen saver.
    pub mod lock;

    /// So long the page of the clock may take to say that it lives: the browser may only just have started. The lock screen has a time of its own.
    pub const PAGE: u64 = 8_000;
    /// The browser starts so long before the time. A look comes every 5 to 7 s, so it has half a minute at least.
    pub const WARM: u64 = 37_000;
    /// So long Windows may take to make the window, before the page can even begin.
    pub const MAKE: u64 = 10_000;
    /// After a page that did not load, it does not come by itself for this long.
    pub const REST: u64 = 600_000;
    /// The end of the click that opened it by hand is no reason to close it.
    pub const TAIL: u64 = 1_000;
    /// Input is left to the page for so long. Then the engine ends it.
    pub const ANSWER: u64 = 1_000;
    pub const LOCK: u64 = 2_000;
    /// The page fades for 250 ms.
    pub const FADE: u64 = 300;
    pub const RETRY: u64 = 1_000;
    pub const STUCK: u64 = 8_000;
    /// The same when Mac_into_pc is closing anyway.
    pub const STUCK_LEAVING: u64 = 3_000;
    /// The front may pass through a window of Windows for a moment.
    pub const AWAY: u64 = 200;
    /// No look for this long: the PC slept. While the window goes there are ten looks a second, so a short gap is sleep already.
    pub const SLEPT: u64 = 30_000;
    pub const NAP: u64 = 2_000;
    /// Whether something plays is the share of busy looks, because the signals of Windows come and go: a film drops out for single
    /// looks, and a PC that nobody uses is busy in some. From this share on, over about a minute, it is a film.
    pub const FILM: f64 = 0.6;
    pub const LONG: f64 = 60_000.0;
    /// To open, the last moments must have been quieter than this, the last looks all calm, and all of it watched for a while.
    pub const QUIET: f64 = 0.33;
    pub const SHORT: f64 = 15_000.0;
    pub const CALM: u64 = 4_000;
    pub const WATCHED: u64 = 25_000;
    /// Nobody asks Windows so soon after an input.
    pub const FRESH_INPUT: u64 = 25_000;
    /// The time is up and it could not open for so long: the time starts anew.
    pub const ENOUGH: u64 = 60_000;
    /// Our own wallpaper stands still from so long before the time. When it is a film, only what is said then can be believed,
    /// so it must be watched for a while. `HUSH`: so long until Windows knows that it stands still.
    pub const AHEAD: u64 = 3_000;
    pub const AHEAD_FILM: u64 = 35_000;
    pub const HUSH: u64 = 2_000;
    /// So long the lock may wait behind UAC or Ctrl+Alt+Del.
    pub const BEHIND: u64 = 60_000;
    const MINUTE: u64 = 60_000;
    /// Looks: far from the time, and within its last 20 s.
    const FAR: u64 = 5_000;
    pub const NEAR: u64 = 1_000;
    /// Nothing to wait for: only a message wakes the thread.
    pub const NEVER: u64 = 3_600_000;

    /// What the engine reads fresh for every step.
    #[derive(Debug, Clone, Copy, Default)]
    pub struct Seen {
        /// When the last input was.
        pub input: u64,
        pub minutes: u32,
        pub locks: bool,
        /// Something wants the screen to stay as it is, by this one look. `why` is for the log.
        pub busy: bool,
        pub why: &'static str,
        /// ... and that may be the film that is our own wallpaper.
        pub film: bool,
        /// Not our desktop: locked, UAC, Ctrl+Alt+Del. `locked`: the PC really is. `prompt`: UAC, but as a window among the others.
        pub secure: bool,
        pub locked: bool,
        pub prompt: bool,
        /// Windows did not answer in time. Then it does not open; whatever is open closes all the same. While the lock screen stands
        /// or a lock is owed, `secure` is known even then.
        pub silent: bool,
        /// The window in front, 0 for none.
        pub front: isize,
        /// Our window: is there, can be seen.
        pub exists: bool,
        pub visible: bool,
        /// Lock screen only. `here`: signing in on it is allowed. `question`: the window in front belongs to Windows Hello.
        /// `bare`: the hook for the keys or the helper process is not there. `gap`: a monitor is not covered. `plays_film`: the cover
        /// shows a film, which keeps the display on. `typed`: when the last key was pressed that our page should have heard.
        pub here: bool,
        pub question: bool,
        pub bare: bool,
        pub gap: bool,
        pub plays_film: bool,
        pub typed: u64,
    }
    impl Seen {
        fn calm(&self) -> bool { !self.busy && !self.secure && !self.silent }
        /// The user sees a screen of Windows, whatever we show.
        fn behind(&self) -> bool { self.secure && !self.locked && !self.prompt }
    }

    /// Why it waits, and in how many of 100 looks of the last minute something played.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct Hold { pub why: &'static str, pub share: u8 }

    /// A share that forgets: what was `over` ago counts a third.
    #[derive(Default)]
    struct Share { busy: f64, all: f64 }
    impl Share {
        fn add(&mut self, busy: bool, gap: u64, over: f64) {
            let keep = (-(gap as f64) / over).exp();
            self.busy = self.busy * keep + if busy { 1.0 - keep } else { 0.0 };
            self.all = self.all * keep + 1.0 - keep;
        }
        fn get(&self) -> f64 { if self.all > 0.0 { self.busy / self.all } else { 0.0 } }
    }

    /// The looks since the last input.
    #[derive(Default)]
    struct Watch { long: Share, short: Share, looked: Option<u64>, time: u64, calm: Option<u64>, why: &'static str }
    impl Watch {
        fn look(&mut self, now: u64, seen: &Seen) {
            if seen.silent { return (self.looked, self.calm) = (None, None); }
            let gap = self.looked.replace(now).map_or(NEAR, |at| now.saturating_sub(at)).min(FAR);
            self.time += gap;
            self.long.add(seen.busy, gap, LONG);
            self.short.add(seen.busy, gap, SHORT);
            if seen.busy { (self.calm, self.why) = (None, seen.why); } else { self.calm.get_or_insert(now); }
        }
        fn film(&self) -> bool { self.time >= WATCHED && self.long.get() >= FILM }
        fn free(&self, now: u64) -> bool {
            self.time >= WATCHED && self.long.get() < FILM && self.short.get() < QUIET && self.calm.is_some_and(|at| now - at >= CALM)
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum Event {
        Look, ByHand, Made(u32, isize), Failed(u32), Alive, End, Locked, NotLocked, Suspend, Resume, Quit,
        /// Somebody wants the PC locked.
        Lock,
        /// Lock screen: a key or click, input that means nothing, the button for the sign-in of Windows.
        Key, Fine, SignIn,
        /// The session was taken to another screen, or ends.
        Lost,
        /// What Windows Hello said to this question.
        Verified(u32), Refused(u32), GaveUp(u32), Missing(u32),
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum Do {
        /// Our own wallpaper stands still, or goes on.
        Hush(bool),
        /// The clock will come soon, and the browser may be off.
        Warm,
        Make(u32),
        Show,
        /// Ask Windows to lock the PC.
        Lock,
        /// The page goes, the black windows go.
        Fade,
        Destroy,
        /// Our window cannot be taken away: end Mac_into_pc.
        Abandon,
        /// To whoever asked by hand: did it open?
        Answer(bool),
        /// The time is up, but it does not come, and why.
        Held(Hold),
        /// The user must know that the PC is not locked.
        Unlocked,
        Log(&'static str),
        /// Lock screen: the flag for the helper process and the hook for the keys, set or taken back.
        Guard(bool),
        /// The question of Windows Hello, and away with it.
        Ask(u32),
        Unask,
        /// Our window should have the front again.
        Front,
        /// Does the page live?
        Ping,
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Phase {
        Off,
        Making { since: u64, by_hand: bool, made: Option<(u64, isize)>, alive: bool },
        /// `mark`: input counts from here. `before`: who had the front, `held`: we had it.
        On { shown: u64, mark: u64, ours: isize, input: Option<u64>, minutes: u32, before: isize, held: bool, away: Option<u64> },
        /// Both in waking time. `awake`: since Windows was asked. `behind`: with UAC or Ctrl+Alt+Del over it; `again`: ask once more after it, `asks`: how often it was.
        Locking { awake: u64, behind: u64, again: bool, asks: u8 },
        Fading { since: u64 },
        /// `made`: the window came into being, or never will. `awake`: how long it has been going, without sleep and jumps of the clock.
        Going { awake: u64, tried: u64, made: bool },
        Closed,
    }

    pub struct Machine {
        safe: bool,
        phase: Phase,
        turn: u32,
        /// Idle time counts from here at the earliest: the end of the last one, of a film, of a lock, of a sleep.
        fresh: u64,
        rest_until: u64,
        looked: u64,
        /// Asked for by hand while the last one was going.
        again: bool,
        /// Mac_into_pc is closing: nothing opens any more, and what is open goes.
        leaving: bool,
        watch: Watch,
        /// How many looks there were.
        looks: u64,
        /// Since when the time is up and no look was calm.
        held: Option<u64>,
        /// The input after which `Held` was said: once is enough until somebody was here again.
        told: Option<u64>,
        /// Since when our wallpaper stands still for us.
        hush: Option<u64>,
        /// For which rest of the user the browser was started: since when it counts.
        warmed: Option<u64>,
        /// The user must still be told that the PC is open: not while a screen of Windows hides it.
        unsaid: bool,
        /// That screen outlasted the picture. When it is gone Windows is asked a last time, and `last` is when.
        owed: bool,
        last: Option<u64>,
        seen: Seen,
        lock: lock::Lock,
    }

    impl Machine {
        pub fn new(safe: bool, now: u64) -> Machine {
            Machine {
                safe, phase: Phase::Off, turn: 0, fresh: now, rest_until: 0, looked: now, again: false, leaving: false,
                watch: Watch::default(), looks: 0, held: None, told: None, hush: None, warmed: None, unsaid: false, owed: false, last: None, seen: Seen::default(),
                lock: lock::Lock::default(),
            }
        }

        #[cfg(test)]
        pub fn is_off(&self) -> bool { self.phase == Phase::Off }
        /// After `Quit`: nothing of ours is on the screen any more.
        pub fn is_closed(&self) -> bool { self.phase == Phase::Closed }
        /// Lock screen: Windows was asked for its lock, and has not locked yet.
        pub fn owes(&self) -> bool { self.lock.owes() }
        /// Something still depends on whether a screen of Windows is up.
        pub fn is_waiting(&self) -> bool { self.unsaid || self.lock.owes() }

        fn left(&self, now: u64, seen: &Seen) -> u64 {
            (u64::from(seen.minutes) * MINUTE).saturating_sub(now.saturating_sub(seen.input.max(self.fresh)))
        }

        /// Only when Windows does not answer: everything else ends after `ENOUGH`.
        fn waits_long(&self, now: u64) -> bool { self.held.is_some_and(|at| now.saturating_sub(at) >= ENOUGH) }

        /// Never quite the same: with an even pace, a signal that repeats itself is hit at the same point again and again and looks like a film.
        fn far(&self) -> u64 { FAR + self.looks * 739 % 2_000 }

        /// How long the engine may sleep when no message comes.
        pub fn wait(&self, now: u64) -> u64 {
            if self.lock.owes() { return 100; }
            match self.phase {
                Phase::Off if self.unsaid => if self.last.is_some() { 100 } else { NEAR }, // the PC may stand open
                Phase::Off if self.safe || self.seen.minutes == 0 => NEVER,
                Phase::Off => match self.left(now, &self.seen) {
                    _ if now < self.rest_until || self.waits_long(now) => self.far(),
                    left if left > 20_000 && self.hush.is_none() => self.far(),
                    0 => NEAR,
                    left => left.clamp(50, NEAR),
                },
                Phase::Making { .. } | Phase::Going { .. } => 100,
                Phase::On { .. } => 250,
                Phase::Locking { .. } => 50,
                Phase::Fading { since } => (since + self.fades()).saturating_sub(now).clamp(10, FADE),
                Phase::Closed => NEVER,
            }
        }

        fn fades(&self) -> u64 { if self.lock.is_on() { lock::LIFT } else { FADE } }

        pub fn step(&mut self, now: u64, seen: &Seen, event: Event) -> Vec<Do> {
            let mut out = Vec::new();
            let gap = now.checked_sub(self.looked);
            // A wish that comes after a long rest of the engine is no sleep: with nothing to wait for it rests for an hour.
            let slept = gap.is_none_or(|gap| gap > SLEPT) && !(event == Event::Lock && self.phase == Phase::Off);
            if gap.is_none() { self.turn_back(now); }
            (self.looked, self.seen) = (now, *seen);
            // A window of an earlier turn, or one that nobody waits for any more.
            if let Event::Made(turn, _) = event {
                let stands = self.lock.is_on() && matches!(self.phase, Phase::On { .. }); // all our windows have one name: this would open the desktop
                if !stands && (turn != self.turn || !matches!(self.phase, Phase::Making { .. } | Phase::Going { .. })) { out.push(Do::Destroy); }
            }
            match event {
                Event::Quit => self.quit(now, seen, &mut out),
                Event::ByHand => match self.phase {
                    _ if self.leaving => out.push(Do::Answer(false)),
                    Phase::Fading { .. } | Phase::Going { .. } => self.again = true, // answered when it opens
                    Phase::On { .. } | Phase::Locking { .. } => out.push(Do::Answer(true)),
                    Phase::Making { .. } | Phase::Off | Phase::Closed => {}
                },
                Event::Lock => self.wanted(now, seen, &mut out),
                _ => {}
            }
            let locked = self.lock.has_locked(now, seen, event);
            self.collect(now, seen, event, locked, &mut out);
            match self.phase {
                Phase::Off => self.off(now, seen, event, slept, &mut out),
                Phase::Making { .. } if self.lock.is_on() => self.arriving(now, seen, event, slept, locked, &mut out),
                Phase::On { .. } if self.lock.is_on() => self.guarded(now, seen, event, slept, locked, &mut out),
                Phase::Making { .. } => self.making(now, seen, event, slept, &mut out),
                Phase::On { .. } => self.on(now, seen, event, slept, &mut out),
                Phase::Locking { .. } => self.locking(now, seen, event, gap.filter(|gap| *gap <= NAP).unwrap_or(0), &mut out),
                Phase::Fading { since } => {
                    if now - since >= self.fades() || seen.secure || slept || matches!(event, Event::Locked | Event::Suspend) { self.leave(now, true, &mut out); }
                }
                Phase::Going { .. } => self.going(now, seen, event, gap.filter(|gap| *gap <= NAP).unwrap_or(0), &mut out),
                Phase::Closed => {}
            }
            self.wallpaper(now, seen, &mut out);
            self.warm(now, seen, &mut out);
            if seen.locked || event == Event::Locked { self.unsaid = false; }
            if self.unsaid && !seen.secure && !seen.silent {
                match self.last {
                    None if self.owed && !self.leaving => {
                        self.last = Some(now);
                        out.push(Do::Lock);
                    }
                    Some(at) if event != Event::NotLocked && now.saturating_sub(at) < LOCK => {}
                    _ => {
                        self.unsaid = false;
                        out.push(Do::Unlocked);
                    }
                }
            }
            if !self.unsaid { (self.owed, self.last) = (false, None); }
            self.guards(&mut out);
            out
        }

        /// The clock went back. It never should, but nothing may wait for a time that is long gone.
        fn turn_back(&mut self, now: u64) {
            self.fresh = self.fresh.min(now);
            self.rest_until = self.rest_until.min(now + REST);
            (self.watch, self.held) = (Watch::default(), None);
            self.hush = self.hush.map(|at| at.min(now));
            self.last = self.last.map(|at| at.min(now));
            self.lock.turn_back(now);
            match &mut self.phase {
                Phase::Fading { since } => *since = now.min(*since),
                Phase::Going { tried, .. } => *tried = now.min(*tried),
                Phase::Off | Phase::Making { .. } | Phase::On { .. } | Phase::Locking { .. } | Phase::Closed => {} // Making and On end in this very step
            }
        }

        /// A film as our own wallpaper makes Windows say that something plays. So it stands still just before the time, and only
        /// what is said then counts. When the clock does not come after all, it goes on.
        fn wallpaper(&mut self, now: u64, seen: &Seen, out: &mut Vec<Do>) {
            let ahead = if seen.film || self.hush.is_some() { AHEAD_FILM } else { AHEAD };
            let still = match self.phase {
                Phase::Off => !self.safe && seen.minutes > 0 && now >= self.rest_until && !self.waits_long(now) && self.left(now, seen) <= ahead,
                Phase::Making { .. } | Phase::On { .. } | Phase::Locking { .. } => true,
                Phase::Fading { .. } | Phase::Going { .. } | Phase::Closed => false,
            };
            if still == self.hush.is_some() { return; }
            self.hush = still.then_some(now);
            out.push(Do::Hush(still));
        }

        /// Once for each rest of the user, and not while something plays: then the clock will not come.
        fn warm(&mut self, now: u64, seen: &Seen, out: &mut Vec<Do>) {
            let since = seen.input.max(self.fresh);
            let soon = self.phase == Phase::Off && !self.safe && seen.minutes > 0 && now >= self.rest_until && seen.calm() && self.left(now, seen) <= WARM;
            if !soon || self.warmed == Some(since) { return; }
            self.warmed = Some(since);
            out.push(Do::Warm);
        }

        fn off(&mut self, now: u64, seen: &Seen, event: Event, slept: bool, out: &mut Vec<Do>) {
            let hushed = self.hush.is_some_and(|at| now - at >= HUSH);
            let anew = slept || seen.secure || matches!(event, Event::Locked | Event::Suspend | Event::Resume);
            if anew { self.fresh = now; }
            self.looks += 1;
            // Our own film may be what plays. The calm looks between its busy ones say nothing either.
            if anew || (seen.film && !hushed) || now.saturating_sub(seen.input) <= FRESH_INPUT {
                self.watch = Watch::default();
            } else {
                self.watch.look(now, seen);
            }
            // The time starts anew with every look at a film, so it counts from its end.
            if self.watch.film() {
                if now.saturating_sub(seen.input) >= u64::from(seen.minutes) * MINUTE { self.held(seen, out); }
                self.fresh = now;
            }

            if event == Event::ByHand && !self.leaving {
                if seen.secure { return out.push(Do::Answer(false)); }
                return self.make(now, true, out);
            }
            if self.safe || seen.minutes == 0 || now < self.rest_until || self.left(now, seen) > 0 { return self.held = None; }
            if !hushed {
                if !seen.silent { self.held = None; }
                return;
            }
            if self.watch.free(now) && seen.calm() { return self.make(now, false, out); }
            let since = *self.held.get_or_insert(now);
            if seen.busy || seen.silent { self.held(seen, out); }
            // Better late than over a film that has just begun.
            if !seen.silent && now - since >= ENOUGH { (self.fresh, self.held) = (now, None); }
        }

        fn held(&mut self, seen: &Seen, out: &mut Vec<Do>) {
            if self.told == Some(seen.input) { return; }
            self.told = Some(seen.input);
            let why = if seen.silent { "Windows does not answer" } else if seen.busy { seen.why } else { self.watch.why };
            out.push(Do::Held(Hold { why, share: (self.watch.long.get() * 100.0).round() as u8 }));
        }

        fn make(&mut self, now: u64, by_hand: bool, out: &mut Vec<Do>) {
            self.turn = self.turn.wrapping_add(1);
            self.again = false;
            self.lock.end(); // `wanted` makes it the lock screen
            self.phase = Phase::Making { since: now, by_hand, made: None, alive: false };
            out.push(Do::Make(self.turn));
        }

        fn making(&mut self, now: u64, seen: &Seen, event: Event, slept: bool, out: &mut Vec<Do>) {
            let Phase::Making { since, by_hand, made, alive } = &mut self.phase else { return };
            match event {
                Event::Made(turn, h) if turn == self.turn => *made = Some((now, h)),
                Event::Alive => *alive = true,
                Event::ByHand => *by_hand = true,
                _ => {}
            }
            let (since, by_hand, made, alive) = (*since, *by_hand, *made, *alive);
            // Nobody has seen anything yet, so there is nothing to fade and nothing to lock.
            let stopped = slept || seen.secure || matches!(event, Event::End | Event::Locked | Event::Suspend | Event::Resume);
            let unwanted = !by_hand && (seen.input > since || seen.minutes == 0);
            if stopped || unwanted {
                out.push(Do::Answer(true));
                return self.leave(now, made.is_some(), out);
            }
            let ready = made.filter(|_| alive);
            let failed = event == Event::Failed(self.turn);
            if failed || (ready.is_none() && now - since >= MAKE) || made.is_some_and(|(at, _)| !alive && now - at >= PAGE) {
                self.rest_until = now + REST;
                out.extend([Do::Log("the screen with the clock did not load"), Do::Answer(false)]);
                return self.leave(now, failed || made.is_some(), out);
            }
            let Some((_, ours)) = ready else { return };
            if by_hand || seen.calm() {
                let mark = if by_hand { now + TAIL } else { since };
                self.phase = Phase::On { shown: now, mark, ours, input: None, minutes: seen.minutes, before: seen.front, held: false, away: None };
                out.extend([Do::Show, Do::Answer(true)]);
            } else if now - since >= MAKE {
                // Something began to play meanwhile. The time stays up: the next calm look tries again, a film starts it anew.
                let fresh = self.fresh;
                self.held(seen, out);
                self.leave(now, true, out);
                self.fresh = fresh;
            }
        }

        fn on(&mut self, now: u64, seen: &Seen, event: Event, slept: bool, out: &mut Vec<Do>) {
            let Phase::On { shown, mark, ours, input, minutes, before, held, away } = &mut self.phase else { return };
            if seen.input > *mark && input.is_none() { *input = Some(now); }
            *held |= seen.front == *ours;
            // Without the focus the window that had it stays in front. That is no other program coming.
            let other = seen.front != 0 && seen.front != *ours && (*held || seen.front != *before);
            if other { away.get_or_insert(now); } else { *away = None; }

            let since = |at: u64| now.saturating_sub(at);
            let unanswered = input.is_some_and(|at| since(at) >= ANSWER);
            let vanished = !seen.visible && since(*shown) >= RETRY;
            let left = away.is_some_and(|at| since(at) >= AWAY);
            let unwanted = *minutes > 0 && seen.minutes == 0;
            // The lock screen hides us already. UAC and Ctrl+Alt+Del do as well, but behind them the PC is open.
            let locks = seen.locks && !self.safe;
            if seen.locked || event == Event::Locked || (seen.secure && !locks) { return self.close(now, out); }
            if unanswered { out.push(Do::Log("the screen with the clock did not end by itself, so it is ended")); }
            if seen.secure || unanswered || vanished || left || unwanted || slept || self.leaving || matches!(event, Event::End | Event::Suspend | Event::Resume) {
                if locks {
                    out.push(Do::Lock);
                    self.phase = Phase::Locking { awake: 0, behind: 0, again: seen.behind(), asks: 0 };
                } else if event == Event::Suspend || slept || self.leaving {
                    self.close(now, out);
                } else {
                    self.fade(now, out);
                }
            }
        }

        /// Nothing but the lock takes the picture away before its time is over, not even sleep or the end of Mac_into_pc.
        fn locking(&mut self, now: u64, seen: &Seen, event: Event, passed: u64, out: &mut Vec<Do>) {
            let Phase::Locking { awake, behind, again, asks } = &mut self.phase else { return };
            if seen.locked || event == Event::Locked { return self.close(now, out); }
            // Windows may refuse to lock from behind UAC or Ctrl+Alt+Del. Only the user can end those.
            if seen.behind() && !self.leaving {
                (*behind, *again) = (*behind + passed, true);
                if *behind < BEHIND { return; }
            } else if std::mem::take(again) && *asks < 3 { // not for ever: Windows may only fail to name the desktop now and then
                (*awake, *asks) = (0, *asks + 1);
                return out.push(Do::Lock);
            } else {
                *awake += passed;
                if event != Event::NotLocked && *awake < LOCK { return; }
            }
            if event != Event::NotLocked { out.push(Do::Log("Windows did not say that it locked the PC")); }
            (self.unsaid, self.owed) = (true, seen.behind());
            if self.leaving || seen.secure { self.close(now, out); } else { self.fade(now, out); }
        }

        fn fade(&mut self, now: u64, out: &mut Vec<Do>) {
            self.fresh = now;
            out.push(Do::Fade);
            self.phase = Phase::Fading { since: now };
        }

        /// At once: nobody sees it fade.
        fn close(&mut self, now: u64, out: &mut Vec<Do>) {
            out.push(Do::Fade);
            self.leave(now, true, out);
        }

        fn leave(&mut self, now: u64, made: bool, out: &mut Vec<Do>) {
            (self.fresh, self.watch, self.held) = (now, Watch::default(), None);
            if made { out.push(Do::Destroy); }
            self.phase = Phase::Going { awake: 0, tried: now, made };
        }

        fn going(&mut self, now: u64, seen: &Seen, event: Event, passed: u64, out: &mut Vec<Do>) {
            let Phase::Going { awake, tried, made } = &mut self.phase else { return };
            match event {
                Event::Made(turn, _) if turn == self.turn => {
                    *made = true;
                    (*awake, *tried) = (0, now);
                    return out.push(Do::Destroy);
                }
                Event::Failed(turn) if turn == self.turn => *made = true,
                _ => {}
            }
            *awake += passed;
            // Around a sleep the thread of our windows gets its full time again: asleep is not dead.
            if matches!(event, Event::Suspend | Event::Resume) { *awake = 0; }
            // What cannot be seen need not be waited for when all ends anyway.
            if self.leaving && !seen.visible { return self.phase = Phase::Closed; }
            // A window that is still being made after so long is destroyed whenever it comes.
            if (*made && !seen.exists) || (!*made && *awake >= MAKE) {
                self.phase = Phase::Off;
                if std::mem::take(&mut self.again) {
                    if seen.secure { out.push(Do::Answer(false)); } else { self.make(now, true, out); }
                }
                return;
            }
            if *made && *awake >= if self.leaving { STUCK_LEAVING } else { STUCK } {
                *awake = 0;
                if seen.visible { out.extend([Do::Log("the screen with the clock cannot be taken away"), Do::Abandon]); }
            } else if *made && now - *tried >= RETRY {
                *tried = now;
                out.push(Do::Destroy);
            }
        }

        /// The rest of the step, and the steps after it, take away what is there.
        fn quit(&mut self, now: u64, seen: &Seen, out: &mut Vec<Do>) {
            self.leaving = true;
            self.again = false;
            out.push(Do::Answer(false));
            match self.phase {
                Phase::Off if !seen.visible => self.phase = Phase::Closed,
                Phase::Making { made, .. } => {
                    if self.lock.is_on() { self.demand(now, out); }
                    self.leave(now, made.is_some(), out);
                }
                Phase::Off | Phase::Fading { .. } => self.leave(now, true, out),
                Phase::On { .. } | Phase::Locking { .. } | Phase::Closed => {}
                Phase::Going { ref mut awake, .. } => *awake = 0,
            }
        }
    }
}

// ---------- commands ----------
enum Msg { Event(Event), Begin(Sender<bool>), Lock(Sender<bool>), Displays, Quit(Sender<()>) }

/// Stays until the engine is done: after `stop` it still has to hear that the PC is locked.
static ENGINE: Mutex<Option<Sender<Msg>>> = Mutex::new(None);
/// It is on the screen.
static SHOWN: AtomicBool = AtomicBool::new(false);
static NAME: Mutex<Option<String>> = Mutex::new(None);
/// The picture of the user, as a data url.
static FACE: Mutex<Option<String>> = Mutex::new(None);
/// What the machine says about the lock screen, for the page.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Shows { lock: bool, ask: &'static str, stuck: bool, here: bool, no_hello: bool }
static SHOWS: Mutex<Shows> = Mutex::new(Shows { lock: false, ask: "", stuck: false, here: false, no_hello: false });
/// Windows Hello can ask on this PC. Believed until Windows says no, and asked anew for every lock screen: a PIN may be set up later.
static HELLO: AtomicBool = AtomicBool::new(true);
/// Without an answer it stays as it is.
fn learn(hello: &AtomicBool, available: Option<bool>) { if let Some(is) = available { hello.store(is, SeqCst); } }
/// Can it help who stands before the cover? Not when this PC has none (`known`), nor when it could not ask on this very screen.
fn has_hello(safe: bool, known: bool, shows: &Shows) -> bool { safe || (known && !shows.no_hello) }

/// The three calls that reach Windows from the lock screen. A safe run and the tests have hands that do nothing.
#[derive(Clone, Copy)]
struct Hands { lock: fn() -> Result<(), String>, ask: fn(isize) -> Reply, unask: fn() }
const WINDOWS: Hands = Hands { lock: || vt_system::power::action("lock"), ask: |h| hello::ask(h as i64, "Sign in to go back to your desktop."), unask: hello::cancel };
const NOBODY: Hands = Hands { lock: || Err("Not in a test or a safe run.".into()), ask: |_| Reply::Missing, unask: || {} };
fn hands(safe: bool) -> Hands { if safe || cfg!(test) { NOBODY } else { WINDOWS } }

fn heard(n: u32, reply: Reply) -> Event {
    match reply { Reply::Verified => Event::Verified(n), Reply::Refused => Event::Refused(n), Reply::GaveUp => Event::GaveUp(n), Reply::Missing => Event::Missing(n) }
}

fn tell(msg: Msg) -> bool { lock(&ENGINE).as_ref().is_some_and(|tx| tx.send(msg).is_ok()) }

pub fn start(app: &AppHandle) {
    let (tx, rx) = channel();
    *lock(&ENGINE) = Some(tx);
    let handle = app.clone();
    if let Err(e) = std::thread::Builder::new().name("vt-saver".into()).spawn(move || Engine::new(handle).work(&rx)) {
        *lock(&ENGINE) = None;
        return log(&format!("no thread for the screen with the clock: {e}"));
    }
    crate::native::hear(app, "settings-changed", |_| { tell(Msg::Event(Event::Look)); });
    // In a company this may ask a server, so not when the page wants to know.
    beside(|| {
        let name = display_name();
        *lock(&NAME) = name;
    });
    beside(face);
}

fn face() {
    let face = crate::account::face();
    *lock(&FACE) = face;
}

/// Returns when nothing of ours is on the screen any more. With `saver_lock` that takes until the PC is locked.
pub fn stop() {
    let (tx, rx) = channel();
    if tell(Msg::Quit(tx)) { let _ = rx.recv_timeout(Duration::from_secs(6)); }
}

/// Alt+F4, from windows_ui::on_event: the window stays until the engine takes it away.
pub fn closing() { tell(Msg::Event(Event::End)); }

#[tauri::command]
pub async fn saver_begin(app: AppHandle) -> Result<(), String> {
    run(move || {
        for label in ["panel", "search"] { windows_ui::hide(&app, label); }
        let (tx, rx) = channel();
        let opened = tell(Msg::Begin(tx)) && rx.recv_timeout(Duration::from_secs(20)).unwrap_or(false);
        if opened { Ok(()) } else { Err(NOT_OPENED.into()) }
    })
    .await
}

#[tauri::command]
pub async fn saver_end(_app: AppHandle) -> Result<(), String> {
    tell(Msg::Event(Event::End));
    Ok(())
}

/// Our lock screen, or with `lock_live` off the one of Windows.
#[tauri::command]
pub async fn lock_begin(app: AppHandle) -> Result<(), String> { run(move || lock_pc(&app)).await }

/// For everything in Mac_into_pc that locks. It ends in a lock, ours or that of Windows, or in an error that says it did not.
pub fn lock_pc(app: &AppHandle) -> Result<(), String> {
    let st = app.state::<AppState>();
    let live = lock(&st.settings).lock_live;
    let ours = || {
        for label in ["panel", "search"] { windows_ui::hide(app, label); }
        let (tx, rx) = channel();
        tell(Msg::Lock(tx)) && rx.recv_timeout(Duration::from_millis(machine::lock::LATE + 1_500)).unwrap_or(false)
    };
    lock_unless(never_locks, live, st.safe, ours, hands(st.safe).lock)
}

/// `never`: a rule of Windows forbids it. Then nothing would ever take our cover away again but Windows Hello, and not every PC has that.
fn lock_unless(never: impl FnOnce() -> bool, live: bool, safe: bool, ours: impl FnOnce() -> bool, windows: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    if !safe && never() { return Err(NEVER_LOCKS.into()); }
    which_lock(live, safe, ours, windows)
}

/// The rule that takes "Lock" away from Windows, for this user or for the whole PC.
fn never_locks() -> bool {
    rule_set(|hive| {
        let (mut value, mut size) = (0u32, 4);
        let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Policies\\System");
        let read = unsafe { RegGetValueW(hive, key, w!("DisableLockWorkstation"), RRF_RT_REG_DWORD, None, Some((&raw mut value).cast()), Some(&mut size)) };
        read.is_ok().then_some(value)
    })
}
fn rule_set(read: impl Fn(HKEY) -> Option<u32>) -> bool { [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().any(|hive| read(hive).is_some_and(|v| v != 0)) }

/// The lock screen is over the desktop now: what others would say on top of it waits.
pub fn covers() -> bool { SHOWN.load(SeqCst) && lock(&SHOWS).lock }

/// `ours`: did our screen come up, or has it asked Windows itself?
fn which_lock(live: bool, safe: bool, ours: impl FnOnce() -> bool, windows: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    if (live || safe) && ours() { return Ok(()); }
    if safe { return Err(NOT_OPENED.into()); }
    windows().map_err(|e| state::plain(e, NOT_LOCKED))
}

/// From the page of the lock screen. "key": a key or click. "windows": the button for the sign-in of Windows. "fine": input that
/// means nothing, like the buttons of the player. "alive": the answer to `saver-ping`. "scene": it goes, and its wallpaper was at
/// this second (`at`) and hour. Nothing of this can open anything: that takes the answer of Windows Hello, which comes to Rust.
#[tauri::command]
pub async fn lock_do(webview: tauri::Webview, what: String, at: Option<f64>, hour: Option<f64>) -> Result<(), String> {
    if webview.label() != SAVER { return Err("Only the lock screen can do that.".into()); }
    if what == "scene" {
        crate::wallpaper::go_on(at, hour);
        return Ok(());
    }
    tell(Msg::Event(said(&what).ok_or("The lock screen does not know that.")?));
    Ok(())
}
fn said(what: &str) -> Option<Event> {
    Some(match what { "key" => Event::Key, "windows" => Event::SignIn, "fine" => Event::Fine, "alive" => Event::Alive, _ => return None })
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct State {
    on: bool, name: String, locks: bool, battery: Option<u8>, charging: bool, scene: String, v: u32, locale: String,
    mode: &'static str, ask: &'static str, here: bool, picture: Option<String>, music: bool, notes: Vec<crate::notes::Count>, safe: bool, stuck: bool, hello: bool, at: Option<f64>, hour: Option<f64>,
}

/// { on: bool, name, locks: bool, battery: number | null, charging: bool, scene, v, locale }. Also sent as `saver-changed`.
/// And { mode: "saver" | "lock", ask: "" | "asking" | "refused" | "locking", here: bool, picture: data url | null, music: bool,
/// notes: [{app, app_id, count}], safe: bool, stuck: bool (Windows refuses to lock), hello: bool (Windows Hello can ask on this PC; without it
/// only Ctrl+Alt+Del helps who is stuck), at, hour: where the scene of the desktop is, or null }.
/// The first call of the page itself says that it lives. `on` is true from the moment its window can be seen.
#[tauri::command]
pub async fn saver_state(app: AppHandle, webview: tauri::Webview) -> Result<Value, String> {
    if webview.label() == SAVER { tell(Msg::Event(Event::Alive)); }
    run(move || serde_json::to_value(state_of(&app)).map_err(|_| "Something went wrong inside Mac_into_pc. Try again.".to_string())).await
}

fn state_of(app: &AppHandle) -> State {
    let st = app.state::<AppState>();
    let shows = *lock(&SHOWS);
    let (locks, scene, desktop, here, music, notes) = {
        let s = lock(&st.settings);
        (s.saver_lock && !st.safe, s.saver_scene.clone(), s.wallpaper.clone(), s.lock_here, shows.lock && s.lock_music, shows.lock && s.lock_notes)
    };
    let battery = vt_system::power::battery();
    let known = lock(&NAME).clone();
    let v = lock(&st.look).wallpaper;
    let same = scene == "wallpaper" || scene == desktop;
    let (at, hour) = if same { crate::wallpaper::moment() } else { None }.unzip();
    State {
        on: SHOWN.load(SeqCst),
        name: known.or_else(account_name).unwrap_or_default(),
        locks,
        battery: battery.as_ref().map(|b| b.percent),
        charging: battery.is_some_and(|b| b.charging),
        scene: scene_of(&scene, &desktop),
        v,
        locale: region(),
        mode: if shows.lock { "lock" } else { "saver" },
        ask: shows.ask,
        here: here && (st.safe || HELLO.load(SeqCst)),
        picture: lock(&FACE).clone(),
        music,
        notes: if notes { crate::notes::counts() } else { Vec::new() },
        safe: st.safe,
        stuck: shows.stuck,
        hello: has_hello(st.safe, HELLO.load(SeqCst), &shows),
        at,
        hour,
    }
}

/// The region of Windows, for the words of the date: "en-IN". The page only knows the language of the display. Empty: not known.
fn region() -> String {
    let mut name = [0u16; 85];
    let n = unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut name) }.max(1) as usize - 1;
    String::from_utf16_lossy(&name[..n])
}

/// "wallpaper" is what is on the desktop now: one of our scenes, else the picture or film there, which the page asks for itself.
fn scene_of(scene: &str, desktop: &str) -> String {
    let same = scene == "wallpaper" && desktop.starts_with("scene:");
    if same { desktop } else { scene }.to_string()
}

fn display_name() -> Option<String> {
    let mut buffer = [0u16; 256];
    let mut size = buffer.len() as u32;
    let known = unsafe { GetUserNameExW(NameDisplay, Some(PWSTR(buffer.as_mut_ptr())), &mut size) };
    known.then(|| text(&buffer)).filter(|n| !n.is_empty())
}

fn account_name() -> Option<String> {
    let mut buffer = [0u16; 257];
    let mut size = buffer.len() as u32;
    unsafe { GetUserNameW(Some(PWSTR(buffer.as_mut_ptr())), &mut size) }.ok()?;
    Some(text(&buffer)).filter(|n| !n.is_empty())
}

fn text(buffer: &[u16]) -> String { String::from_utf16_lossy(buffer.split(|c| *c == 0).next().unwrap_or_default()).trim().to_string() }

// ---------- the engine ----------
struct Engine {
    app: AppHandle,
    machine: Machine,
    windows: Asker,
    window: isize,
    before: isize,
    black: Option<Black>,
    /// Lock screen: black behind our own window, in case its page stops painting. Since when that window is up.
    under: Option<Black>,
    shown: Option<Instant>,
    hands: Hands,
    /// The last window in front that was not ours, and when the lock screen was asked for: for the log.
    front: isize,
    wished: Instant,
    asked: Vec<Sender<bool>>,
    /// Who waits for the end.
    leaving: Vec<Sender<()>>,
    sent: Option<State>,
    /// When the picture was put on top last, when the page was told last, when the helper was looked at last.
    topped: Instant,
    said: Instant,
    tended: Instant,
    /// Lock screen: the flag and the hook are set. It is on, and our banner was sent away. A monitor is not covered.
    guarding: bool,
    covering: bool,
    gap: bool,
}

impl Engine {
    fn new(app: AppHandle) -> Engine {
        let (safe, says) = { let st = app.state::<AppState>(); (st.safe, lockscreen::says_locked(&st.dir)) };
        Engine {
            app, machine: Machine::new(safe, idle::now()).knowing(says), windows: Asker::new(answer), window: 0, before: 0, black: None, under: None, shown: None,
            hands: hands(safe), front: 0, wished: Instant::now(), asked: Vec::new(), leaving: Vec::new(),
            sent: None, topped: Instant::now(), said: Instant::now(), tended: Instant::now(), guarding: false, covering: false, gap: false,
        }
    }

    /// The only thread of this module that lives while nothing is on. It sleeps 5 s between two looks (1 s in the last 20 s before
    /// the time), and until a message comes when it is switched off or in a safe run. The side thread wakes only when it is asked.
    fn work(&mut self, rx: &Receiver<Msg>) {
        let mut wait = 50;
        loop {
            let msg = match rx.recv_timeout(Duration::from_millis(wait)) {
                Ok(m) => m,
                Err(RecvTimeoutError::Timeout) => Msg::Event(Event::Look),
                Err(RecvTimeoutError::Disconnected) => return,
            };
            guard(|| match msg {
                Msg::Event(e) => self.turn(e),
                Msg::Begin(answer) => {
                    self.asked.push(answer);
                    self.turn(Event::ByHand);
                }
                Msg::Lock(answer) => {
                    self.asked.push(answer);
                    self.turn(Event::Lock);
                }
                Msg::Displays => self.displays(),
                Msg::Quit(done) => {
                    self.leaving.push(done);
                    self.turn(Event::Quit);
                }
            });
            if self.machine.is_closed() {
                *lock(&ENGINE) = None;
                for done in self.leaving.drain(..) { let _ = done.send(()); }
                return;
            }
            wait = self.machine.wait(idle::now()).max(10);
        }
    }

    fn turn(&mut self, event: Event) {
        if let Event::Made(_, h) = event { self.window = h; }
        let now = idle::now();
        let seen = self.look(now);
        let knew = self.machine.says_locked();
        let todo = self.machine.step(now, &seen, event);
        let (st, says) = (self.app.state::<AppState>(), self.machine.says_locked());
        if says != knew && !st.safe { lockscreen::keep_says_locked(&st.dir, says); }
        // Before anything is done: a page that comes up asks at once what it is.
        let shows = Shows { lock: self.machine.is_lock(), ask: self.machine.ask(), stuck: self.machine.is_stuck(), here: seen.here, no_hello: self.machine.has_no_hello() };
        let changed = std::mem::replace(&mut *lock(&SHOWS), shows) != shows;
        for what in todo { self.act(what, &seen); }
        if changed && SHOWN.load(SeqCst) { self.say(); }
        // A window that is gone leaves the desktop open until Windows has locked: then black at once, in front of everything.
        if shows.lock && self.under.is_none() && self.shown.is_some_and(|at| at.elapsed() > UNDER || !seen.exists) { self.under = Black::under(if seen.exists { self.window } else { 0 }); }
        if !seen.exists { self.window = 0; }
        // By the clock: while a mouse moves over a black window there is no quiet moment.
        if SHOWN.load(SeqCst) {
            if due(&mut self.topped, Duration::from_secs(1)) { self.on_top(); }
            if due(&mut self.said, Duration::from_secs(2)) { self.say(); }
            if shows.lock { lockscreen::stands(self.window, if seen.question { seen.front } else { 0 }, shows.ask == "asking"); }
        }
        if self.guarding && due(&mut self.tended, Duration::from_secs(2)) { lockscreen::tend(&self.app, &self.app.state::<AppState>().dir); }
        let covering = covers();
        if covering && !self.covering {
            let app = self.app.clone();
            beside(move || windows_ui::hide(&app, "banner")); // it says what is in a message
        }
        self.covering = covering;
    }

    /// A banner or bar that came up since lies over the picture. The lock screen also looks whether every monitor has its cover.
    fn on_top(&mut self) {
        let as_lock = self.machine.is_lock();
        if as_lock {
            if !self.fits() { self.cover_others(); }
            self.gap = !self.fits();
            // Without our own window the black one behind it is the cover.
            let under = self.under.iter().filter(|_| self.window == 0);
            for h in self.black.iter().chain(under).flat_map(|b| &b.windows) { on_top(*h); }
        }
        on_top(self.window);
    }

    fn fits(&self) -> bool {
        let sheets: Vec<Rect> = self.black.iter().chain(&self.under).flat_map(|b| b.places.iter().copied()).collect();
        // Before there is black behind our own window, that window alone has the first monitor.
        fits(&monitors(), self.under.is_none().then(|| vt_win::primary_monitor().0), &sheets)
    }

    /// Lock screen: new black for the monitors as they are now. It stands before the old one goes.
    fn cover_others(&mut self) {
        if self.under.is_some() { if let Some(new) = Black::under(self.window) { self.under = Some(new); } }
        match Black::start(true) {
            Some(new) => self.black = Some(new),
            None if monitors().len() < 2 => self.black = None,
            None => {}
        }
    }

    fn look(&mut self, now: u64) -> Seen {
        let (minutes, locks, film, here, shows_film) = {
            let st = self.app.state::<AppState>();
            let s = lock(&st.settings);
            let film = is_film(&s.wallpaper);
            (s.saver_minutes, s.saver_lock, film, s.lock_here && (st.safe || HELLO.load(SeqCst)), film && scene_of(&s.saver_scene, &s.wallpaper) == "wallpaper")
        };
        // When Windows does not say, somebody is there: then it never comes, and goes.
        let input = idle::last_input().unwrap_or(now);
        // Not asked for while somebody is typing: it could not come anyway.
        let quiet = now.saturating_sub(input) > machine::FRESH_INPUT || self.window != 0 || self.machine.is_waiting();
        // While it is on only the lock matters, and nothing may wait for it.
        let shown = SHOWN.load(SeqCst);
        let patience = Duration::from_millis(if self.window != 0 { 50 } else { 1000 });
        // Nor while a lock is owed: what plays may take for ever to say.
        let said = if quiet { self.windows.ask(!shown && !self.machine.owes(), patience) } else { Some(Said::default()) };
        let h = HWND(self.window as _);
        let exists = self.window != 0 && unsafe { IsWindow(Some(h)) }.as_bool();
        let front = unsafe { GetForegroundWindow() }.0 as isize;
        let guards = self.machine.is_lock() && shown;
        let question = guards && front != 0 && front != self.window && lockscreen::is_question(front, self.window);
        if guards && front != self.window && std::mem::replace(&mut self.front, front) != front && front != 0 {
            let program = lockscreen::program(HWND(front as _));
            log(&format!("in front of the lock screen: {}{}", program.rsplit('\\').next().unwrap_or_default(), if question { ", which asks for the sign-in" } else { "" }));
        }
        Raw {
            input, minutes, locks, film, here, said, front, exists,
            // This asks no other program, so it is known even when that thread hangs.
            other: said.is_none() && (self.machine.is_lock() || self.machine.owes()) && idle::other_desktop(),
            visible: exists && unsafe { IsWindowVisible(h) }.as_bool(),
            stands: guards,
            safe: self.app.state::<AppState>().safe,
            question,
            bare: lockscreen::bare(),
            gap: self.gap,
            plays_film: shows_film,
            typed: lockscreen::typed(),
        }
        .seen()
    }

    fn act(&mut self, what: Do, seen: &Seen) {
        match what {
            Do::Hush(still) => crate::wallpaper::pause_for(SAVER, still),
            Do::Warm => crate::native::warm(&self.app),
            Do::Make(turn) => {
                let (app, as_lock) = (self.app.clone(), self.machine.is_lock());
                crate::wallpaper::ask_moment(&app);
                if as_lock {
                    (self.front, self.wished) = (0, Instant::now());
                    beside(face);
                    // Also with `lock_here` off: should Windows refuse to lock, the page must know what is left.
                    if !app.state::<AppState>().safe { beside(|| learn(&HELLO, hello::available())); }
                }
                beside(move || {
                    let made = guard(|| make(&app, as_lock)).unwrap_or_else(|| Err("it stopped".into()));
                    tell(Msg::Event(match made {
                        Ok(h) => Event::Made(turn, h),
                        Err(e) => {
                            log(&format!("the screen with the clock was not made: {e}"));
                            Event::Failed(turn)
                        }
                    }));
                });
            }
            Do::Show => self.show(seen.front),
            Do::Lock => {
                let ask = self.hands.lock;
                beside(move || {
                    if let Err(e) = ask() {
                        log(&format!("Windows did not lock the PC: {e}"));
                        tell(Msg::Event(Event::NotLocked));
                    }
                });
            }
            Do::Fade => {
                SHOWN.store(false, SeqCst);
                (self.under, self.shown) = (None, None); // first: the page is about to fade
                self.say();
                self.black = None;
            }
            Do::Guard(on) => {
                let dir = self.app.state::<AppState>().dir.clone();
                (self.guarding, self.tended) = (on, Instant::now());
                if on { lockscreen::arm(&self.app, &dir); } else { lockscreen::disarm(&dir); }
            }
            Do::Ask(n) => {
                // Without our own window the black one is what the user sees.
                let black = || self.under.as_ref().and_then(|b| b.windows.first().copied()).unwrap_or(0);
                let (ask, window) = (self.hands.ask, if self.window != 0 { self.window } else { black() });
                beside(move || {
                    let reply = guard(|| ask(window)).unwrap_or(Reply::GaveUp);
                    log(&format!("Windows Hello: {reply:?}"));
                    tell(Msg::Event(heard(n, reply)));
                });
            }
            Do::Unask => beside(self.hands.unask),
            Do::Front => {
                let h = self.window;
                beside(move || { take_front(h, 0, true); });
            }
            Do::Ping => { let _ = self.app.emit("saver-ping", ()); }
            Do::Destroy => self.destroy(),
            // The thread of our windows no longer answers, so nothing of ours works any more. The taskbar first, but not for ever.
            Do::Abandon => {
                let (tx, rx) = channel();
                beside(move || {
                    state::restore_taskbar();
                    let _ = tx.send(());
                });
                let _ = rx.recv_timeout(Duration::from_secs(2));
                std::process::exit(1);
            }
            Do::Held(h) => log(&format!("the screen with the clock waits: {} ({} % of the last minute)", h.why, h.share)),
            // The menu bar shows one sentence for a few seconds, as when a menu did not work.
            Do::Unlocked => { let _ = self.app.emit("menu-failed", NOT_LOCKED); }
            Do::Answer(opened) => for a in self.asked.drain(..) { let _ = a.send(opened); },
            Do::Log(text) => log(text),
        }
    }

    fn show(&mut self, before: isize) {
        self.before = before;
        SHOWN.store(true, SeqCst);
        if let Some(w) = self.app.get_webview_window(SAVER) { let _ = w.show(); } // only asks the thread of the windows
        let h = self.window;
        on_top(h);
        let insists = self.machine.is_lock();
        if insists { log(&format!("the lock screen came up after {} ms", self.wished.elapsed().as_millis())); }
        beside(move || if !take_front(h, before, insists) { log("Windows did not give the focus to the screen with the clock"); });
        self.shown = Some(Instant::now());
        self.say();
        self.black = Black::start(insists);
        self.gap = false;
    }

    fn say(&mut self) {
        let now = state_of(&self.app);
        if self.sent.as_ref() == Some(&now) { return; }
        let _ = self.app.emit("saver-changed", &now);
        self.sent = Some(now);
    }

    fn destroy(&mut self) {
        let (ours, before) = (self.window, std::mem::take(&mut self.before));
        let had_front = ours != 0 && unsafe { GetForegroundWindow() }.0 as isize == ours;
        if had_front && before != 0 {
            // While we are in front we may pass it on. Only now, not when the fading began: the first key must be up again.
            briefly(move || unsafe {
                let h = HWND(before as _);
                if IsWindow(Some(h)).as_bool() && !IsHungAppWindow(h).as_bool() { let _ = SetForegroundWindow(h); }
            });
        }
        if ours != 0 { let _ = unsafe { ShowWindowAsync(HWND(ours as _), SW_HIDE) }; }
        if let Some(w) = self.app.get_webview_window(SAVER) { let _ = w.destroy(); }
        self.sent = None;
    }

    /// A monitor came, went or changed its size.
    fn displays(&mut self) {
        if !SHOWN.load(SeqCst) { return; }
        let app = self.app.clone();
        beside(move || if let Some(w) = app.get_webview_window(SAVER) { windows_ui::place(&w, vt_win::primary_monitor().0) });
        if self.machine.is_lock() { return self.cover_others(); }
        self.black = None;
        self.black = Black::start(false);
    }
}

/// What was read for one look. `said`: None when Windows did not answer; then `other` says whether another desktop has the input.
/// `stands`: the lock screen is on the screen. What follows it counts only then.
#[derive(Clone, Copy, Default)]
struct Raw {
    input: u64, minutes: u32, locks: bool, film: bool, here: bool, said: Option<Said>, other: bool, front: isize, exists: bool, visible: bool,
    stands: bool, safe: bool, question: bool, bare: bool, gap: bool, plays_film: bool, typed: u64,
}
impl Raw {
    fn seen(self) -> Seen {
        let Raw { input, minutes, locks, film, here, said, other, front, exists, visible, stands, safe, question, bare, gap, plays_film, typed } = self;
        let plays = said.and_then(|s| s.plays);
        Seen {
            input,
            minutes,
            locks,
            busy: plays.is_some(),
            why: match plays {
                Some(Plays::Display) => "a program keeps the display on",
                Some(Plays::Covered) => "a program fills a monitor",
                Some(Plays::Presentation) => "a presentation or a game runs",
                None => "",
            },
            film: film && plays == Some(Plays::Display),
            secure: said.map_or(other, |s| s.secure),
            locked: said.is_some_and(|s| s.locked),
            prompt: said.is_some_and(|s| s.prompt),
            silent: said.is_none(),
            front,
            exists,
            visible,
            here,
            question: stands && question,
            bare: stands && !safe && bare,
            gap: stands && gap,
            plays_film: stands && plays_film,
            typed: if stands { typed } else { 0 },
        }
    }
}

/// Is it so long ago? Then it counts from now.
fn due(at: &mut Instant, every: Duration) -> bool {
    let due = at.elapsed() >= every;
    if due { *at = Instant::now(); }
    due
}

/// Does every monitor have a black window of exactly its size? `first`: this one needs none.
fn fits(monitors: &[Rect], first: Option<Rect>, sheets: &[Rect]) -> bool { monitors.iter().all(|m| Some(*m) == first || sheets.contains(m)) }

/// What Windows said about one moment.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Said { secure: bool, locked: bool, prompt: bool, plays: Option<Plays> }

/// `all`: also whether something plays.
fn answer(all: bool) -> Said {
    let (locked, prompt, other) = (idle::locked(), idle::asks(), idle::other_desktop());
    Said { secure: locked || prompt || other, locked, prompt: prompt && !other, plays: if all { idle::playing(vt_win::fullscreen_in_front) } else { None } }
}

/// Asks on a thread of its own, because an answer of Windows may take for ever. One question at a time: a hung one costs one thread.
struct Asker { questions: Option<Sender<bool>>, answers: Receiver<Said>, open: Option<(Instant, bool)> }
impl Asker {
    /// An answer older than this says nothing about now.
    const FRESH: Duration = Duration::from_secs(1);

    fn new(answer: impl Fn(bool) -> Said + Send + 'static) -> Asker {
        let ((ask, asked), (say, answers)) = (channel::<bool>(), channel());
        let thread = std::thread::Builder::new().name("vt-saver-asks".into()).spawn(move || {
            for all in asked {
                // After a crash inside: as if it were locked, so that nothing opens.
                let said = guard(|| answer(all)).unwrap_or(Said { secure: true, prompt: true, ..Said::default() });
                if say.send(said).is_err() { return; }
            }
        });
        if let Err(e) = &thread { log(&format!("no thread that asks Windows: {e}")); }
        Asker { questions: thread.is_ok().then_some(ask), answers, open: None }
    }

    /// None: no answer within `patience`. The question stays open, and nobody asks again before it is answered.
    fn ask(&mut self, all: bool, patience: Duration) -> Option<Said> {
        let until = Instant::now() + patience;
        loop {
            let (since, had_all) = match self.open {
                Some(open) => open,
                None => {
                    self.questions.as_ref()?.send(all).ok()?;
                    *self.open.insert((Instant::now(), all))
                }
            };
            let said = self.answers.recv_timeout(until.saturating_duration_since(Instant::now())).ok()?;
            self.open = None;
            if since.elapsed() <= Self::FRESH && (had_all || !all) { return Some(said); }
        }
    }
}

fn beside(f: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().spawn(move || { guard(f); }) { log(&format!("no thread: {e}")); }
}

/// Something that should take no time but asks other programs: waited for 200 ms, then it goes on without us.
fn briefly(f: impl FnOnce() + Send + 'static) {
    let (tx, rx) = channel();
    beside(move || {
        f();
        let _ = tx.send(());
    });
    let _ = rx.recv_timeout(Duration::from_millis(200));
}

fn on_top(h: isize) {
    if h == 0 { return; }
    let _ = unsafe { SetWindowPos(HWND(h as _), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) };
}

/// The first key must not reach the program behind. Not with `set_focus`: that presses Alt when Windows refuses, which counts as
/// input and would end the picture at once. Windows refuses while the last input is fresh, so it is tried a few times.
/// `insists`: the lock screen, which takes it from whoever has it. False: Windows did not give it.
fn take_front(ours: isize, before: isize, insists: bool) -> bool {
    let h = HWND(ours as _);
    let front = || unsafe { GetForegroundWindow() }.0 as isize;
    for wait in [20u64, 60, 150, 300, 600, 1500] {
        std::thread::sleep(Duration::from_millis(wait));
        if !SHOWN.load(SeqCst) || !unsafe { IsWindow(Some(h)) }.as_bool() { return true; } // gone: nobody wants it any more
        if !unsafe { IsWindowVisible(h) }.as_bool() { continue; }
        // Another program has come up meanwhile: that ends the picture, so the front is not taken from it.
        if front() == ours || (!insists && front() != 0 && front() != before) { return true; }
        if unsafe { SetForegroundWindow(h) }.as_bool() && front() == ours { return true; }
        let before = if insists { front() } else { before };
        let theirs = HWND(before as _);
        if before == 0 || unsafe { IsHungAppWindow(theirs) }.as_bool() { continue; } // joined to a hung program we would hang with it
        unsafe {
            let (me, them) = (GetCurrentThreadId(), GetWindowThreadProcessId(theirs, None));
            if them != 0 && them != me && AttachThreadInput(me, them, true).as_bool() {
                let _ = SetForegroundWindow(h);
                let _ = AttachThreadInput(me, them, false);
            }
        }
        if front() == ours { return true; }
    }
    false
}

// ---------- its window ----------
/// Hidden, and on its place. Blocks until it exists: not on the engine.
fn make(app: &AppHandle, as_lock: bool) -> Result<isize, String> {
    let until = Instant::now() + Duration::from_secs(5);
    while app.get_webview_window(SAVER).is_some() {
        if Instant::now() > until { return Err("the last one is still there".into()); }
        std::thread::sleep(Duration::from_millis(20));
    }
    let w = build(app, as_lock).map_err(|e| e.to_string())?;
    let h = windows_ui::hwnd(&w).ok_or("it has no window")?;
    windows_ui::attribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND);
    windows_ui::attribute(h, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
    let raw = h.0 as isize;
    w.run_on_main_thread(move || unsafe {
        let h = HWND(raw as *mut _);
        if !SetWindowSubclass(h, Some(window_proc), 1, 0).as_bool() { return log("the screen with the clock hears nothing from Windows"); }
        SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE)); // window_proc adds its style
        if let Err(e) = WTSRegisterSessionNotification(h, NOTIFY_FOR_THIS_SESSION) { log(&format!("the lock is not reported: {e}")); }
        // PCs that never sleep deeply tell only those who ask.
        match RegisterSuspendResumeNotification(HANDLE(h.0), DEVICE_NOTIFY_WINDOW_HANDLE) {
            Ok(p) => POWER.store(p.0, SeqCst),
            Err(e) => log(&format!("sleep is not reported: {e}")),
        }
    })
    .map_err(|e| e.to_string())?;
    windows_ui::place(&w, vt_win::primary_monitor().0);
    Ok(raw)
}

fn build(app: &AppHandle, as_lock: bool) -> tauri::Result<WebviewWindow> {
    let _page = crate::native::browser::making();
    WebviewWindowBuilder::new(app, SAVER, WebviewUrl::App("saver.html".into()))
        .title("Mac_into_pc clock")
        .inner_size(800.0, 600.0)
        .decorations(false)
        .skip_taskbar(true)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .transparent(true)
        .background_color(tauri::window::Color(0, 0, 0, 0))
        .always_on_top(true)
        .shadow(false)
        .focused(false)
        .visible(false)
        .initialization_script(if as_lock { "" } else { NO_POINTER }) // the lock screen has buttons
        .data_directory(app.state::<AppState>().dir.join("webview"))
        .additional_browser_args(windows_ui::BROWSER)
        .disable_drag_drop_handler()
        .browser_accelerator_keys(false)
        .general_autofill_enabled(false)
        .on_navigation(windows_ui::allowed)
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .build()
}

static POWER: AtomicIsize = AtomicIsize::new(0);

/// What Windows tells our window about the session and the power.
fn told(msg: u32, wp: usize) -> Option<Event> {
    Some(match (msg, wp as u32) {
        (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK) => Event::Locked,
        (WM_WTSSESSION_CHANGE, WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT | WTS_SESSION_LOGOFF) => Event::Lost,
        // Somebody signs out or shuts down. Should it not come to that after all, the session must be locked.
        (WM_QUERYENDSESSION, _) => Event::Lost,
        (WM_POWERBROADCAST, PBT_APMSUSPEND) => Event::Suspend,
        (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND) => Event::Resume,
        _ => return None,
    })
}

unsafe extern "system" fn window_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if let Some(e) = told(msg, wp.0) { tell(Msg::Event(e)); }
    match msg {
        WM_STYLECHANGING if wp.0 as i32 == GWL_EXSTYLE.0 && lp.0 != 0 => {
            let s = &mut *(lp.0 as *mut STYLESTRUCT);
            s.styleNew = (s.styleNew | WS_EX_TOOLWINDOW.0) & !WS_EX_APPWINDOW.0; // not in Alt+Tab
        }
        WM_DISPLAYCHANGE => { tell(Msg::Displays); }
        WM_NCDESTROY => {
            let _ = WTSUnRegisterSessionNotification(h);
            let power = POWER.swap(0, SeqCst);
            if power != 0 { let _ = UnregisterSuspendResumeNotification(HPOWERNOTIFY(power)); }
        }
        _ => {}
    }
    DefSubclassProc(h, msg, wp, lp)
}

// ---------- the other monitors ----------
/// The page of the lock screen has all of the screen by then.
const UNDER: Duration = Duration::from_millis(900);
/// Black windows over every monitor but the first. Dropping it takes them away. `places`: only of those that Windows made.
struct Black { thread: u32, windows: Vec<isize>, places: Vec<Rect> }
impl Drop for Black {
    // When the thread is gone already, so are its windows.
    fn drop(&mut self) { let _ = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) }; }
}

/// How black comes: softly for the screen saver. For the lock screen at once, or the desktop would shine through; `Under` lies
/// directly behind this window of ours, or in front of everything when that is 0.
#[derive(Clone, Copy, PartialEq)]
enum Comes { Softly, AtOnce, Under(isize) }

impl Black {
    fn start(at_once: bool) -> Option<Black> {
        let first = vt_win::primary_monitor().0;
        let others: Vec<Rect> = monitors().into_iter().filter(|m| *m != first).collect();
        if others.is_empty() { None } else { Black::over(others, if at_once { Comes::AtOnce } else { Comes::Softly }) }
    }
    fn under(ours: isize) -> Option<Black> { Black::over(vec![vt_win::primary_monitor().0], Comes::Under(ours)) }
    /// Not softly: they are to be seen when this returns.
    fn over(places: Vec<Rect>, how: Comes) -> Option<Black> {
        let (tx, rx) = channel();
        beside(move || cover(&places, how, &tx));
        rx.recv_timeout(Duration::from_secs(1)).ok()
    }
}

fn monitors() -> Vec<Rect> {
    unsafe extern "system" fn each(_: HMONITOR, _: HDC, r: *mut RECT, list: LPARAM) -> BOOL {
        let (r, list) = (&*r, &mut *(list.0 as *mut Vec<Rect>));
        list.push(Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top });
        true.into()
    }
    let mut list: Vec<Rect> = Vec::new();
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut list as isize)) };
    list
}

/// What the engine hears of the mouse over a black window. `from`: where it was when that came up. `told`: when a movement was said last.
struct Ear { began: Instant, from: POINT, told: Option<Instant> }
impl Ear {
    fn hears(&mut self, msg: u32, at: POINT, now: Instant, shows: Shows) -> Option<Event> {
        let moves = msg == WM_MOUSEMOVE;
        // Windows also reports a mouse that lies still when a window comes up under it.
        let real = moves && at != self.from || matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN);
        if !real || now.saturating_duration_since(self.began) <= Duration::from_secs(1) { return None; }
        if moves {
            // A mouse moves a hundred times a second: the engine need not hear of each.
            if self.told.is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(400)) { return None; }
            self.told = Some(now);
        }
        // Signing in on the lock screen begins with a click, so that a movement may just look for the pointer.
        Some(if !shows.lock { Event::End } else if shows.here && moves { Event::Fine } else { Event::Key })
    }
}

fn cover(places: &[Rect], how: Comes, ready: &Sender<Black>) {
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(black_proc), hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0), lpszClassName: w!("MacIntoPcBlack"), ..Default::default() };
        RegisterClassW(&class); // the second time it is there already
        let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let (windows, places): (Vec<HWND>, Vec<Rect>) = places
            .iter()
            .filter_map(|r| CreateWindowExW(style, w!("MacIntoPcBlack"), w!("Mac_into_pc clock"), WS_POPUP, r.x, r.y, r.w, r.h, None, None, None, None).ok().map(|h| (h, *r)))
            .unzip();
        // Every second: is it still on? So they go even if nobody tells them.
        if let Some(h) = windows.first() { SetTimer(Some(*h), 1, 1000, None); }
        let soft = how == Comes::Softly;
        // Never for a moment in front of our window: placed behind it and shown in one step.
        let after = match how { Comes::Under(ours) if ours != 0 => HWND(ours as _), _ => HWND_TOPMOST };
        if !soft { for (h, r) in windows.iter().zip(&places) { let _ = SetWindowPos(*h, Some(after), r.x, r.y, r.w, r.h, SWP_NOACTIVATE | SWP_SHOWWINDOW); } }
        // Nobody waits any more: then this drops it, and they go again.
        let _ = ready.send(Black { thread: GetCurrentThreadId(), windows: windows.iter().map(|h| h.0 as isize).collect(), places });
        if soft { for h in &windows { let _ = AnimateWindow(*h, 600 / windows.len() as u32, AW_BLEND); } }
        let (mut ear, mut msg) = (Ear { began: Instant::now(), from: POINT::default(), told: None }, MSG::default());
        let _ = GetCursorPos(&mut ear.from);
        while !windows.is_empty() && GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if msg.message == WM_TIMER && !SHOWN.load(SeqCst) { break; }
            let shows = *lock(&SHOWS);
            if let Some(e) = ear.hears(msg.message, msg.pt, Instant::now(), shows) { tell(Msg::Event(e)); }
            DispatchMessageW(&msg);
        }
        for h in windows {
            if !matches!(how, Comes::Under(_)) { let _ = AnimateWindow(h, 200, AW_BLEND | AW_HIDE); }
            let _ = DestroyWindow(h);
        }
    }
}

unsafe extern "system" fn black_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_SETCURSOR => {
            SetCursor(None);
            LRESULT(1)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

// ---------- the lock screen of Windows ----------
const UNREADABLE: &str = "Windows could not open the picture of the desktop.";
const NOT_TAKEN: &str = "Windows did not take this picture for the lock screen.";
const FORBIDDEN: &str = "This PC does not allow another picture on the lock screen.";
const LATE: &str = "Windows did not answer in time. Look at the lock screen first.";

/// Puts the wallpaper on the lock screen of Windows. Only when the user asks for it.
#[tauri::command]
pub async fn lock_picture(app: AppHandle) -> Result<(), String> {
    run(move || {
        let st = app.state::<AppState>();
        if st.safe { return Err("A safe run does not change the lock screen.".into()); }
        let wallpaper = lock(&st.settings).wallpaper.clone();
        let still = match crate::wallpaper::seen(&app) { Some(crate::wallpaper::Seen::Still(_, png)) => Some(png.to_vec()), _ => None };
        let picture = picture_for(&wallpaper, vt_win::wallpaper_path(), still)?;
        if policy() { return Err(FORBIDDEN.into()); }
        // Windows may hang here for ever; the user gets an answer all the same.
        let (tx, rx) = channel();
        beside(move || { let _ = tx.send(set_lock_picture(&picture)); });
        rx.recv_timeout(Duration::from_secs(15)).unwrap_or(Err(LATE)).map_err(Into::into)
    })
    .await
}

#[derive(Debug, PartialEq)]
enum Picture { File(String), Content(Vec<u8>) }

/// `windows`: the picture that Windows itself has on the desktop. `still`: what a scene or film of ours last looked like.
fn picture_for(setting: &str, windows: Option<String>, still: Option<Vec<u8>>) -> Result<Picture, String> {
    if setting.is_empty() { return windows.map(Picture::File).ok_or_else(|| "There is no picture on the desktop, only a colour.".into()); }
    let path = Path::new(setting);
    if setting.starts_with("scene:") || is_film(setting) {
        return still.map(Picture::Content).ok_or_else(|| "This wallpaper has no still picture yet. Try again in a moment.".into());
    }
    if !path.is_file() { return Err("The picture of the desktop is no longer there.".into()); }
    Ok(Picture::File(setting.replace('/', "\\")))
}

/// The setting `wallpaper` names a film of the user.
fn is_film(setting: &str) -> bool {
    let kind = Path::new(setting).extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    let picture = ["jpg", "jpeg", "jfif", "png", "bmp", "gif", "tif", "tiff", "webp", "heic", "avif"].contains(&kind.as_str());
    !setting.is_empty() && !setting.starts_with("scene:") && !picture
}

/// The rules of a company: the lock screen may not be changed, or has a fixed picture.
fn policy() -> bool {
    let set = |name: PCWSTR| {
        let (mut data, mut size) = ([0u8; 1024], 1024);
        let key = w!("SOFTWARE\\Policies\\Microsoft\\Windows\\Personalization");
        let read = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key, name, RRF_RT_ANY, None, Some(data.as_mut_ptr().cast()), Some(&mut size)) };
        read.is_ok() && data[..(size as usize).min(data.len())].iter().any(|b| *b != 0)
    };
    set(w!("NoChangingLockScreen")) || set(w!("LockScreenImage"))
}

fn set_lock_picture(picture: &Picture) -> Result<(), &'static str> {
    let unreadable = |e: windows::core::Error| {
        log(&format!("the picture for the lock screen: {e}"));
        UNREADABLE
    };
    let content = match picture {
        Picture::Content(bytes) => in_memory(bytes).map_err(unreadable)?,
        Picture::File(path) => {
            let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path)).and_then(|a| a.join()).map_err(unreadable)?;
            if LockScreen::SetImageFileAsync(&file).and_then(|a| a.join()).is_ok() { return Ok(()); }
            // Windows keeps its own copy of a wallpaper under a name without an ending, which it may refuse: then its content.
            file.OpenAsync(FileAccessMode::Read).and_then(|a| a.join()).map_err(unreadable)?
        }
    };
    LockScreen::SetImageStreamAsync(&content).and_then(|a| a.join()).map_err(|e| {
        log(&format!("the lock screen kept its picture: {e}"));
        if e.code() == E_ACCESSDENIED { FORBIDDEN } else { NOT_TAKEN }
    })
}

fn in_memory(bytes: &[u8]) -> windows::core::Result<IRandomAccessStream> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(bytes)?;
    writer.StoreAsync()?.join()?;
    writer.DetachStream()?; // or the stream closes with the writer
    stream.Seek(0)?;
    stream.cast()
}

#[cfg(test)]
mod tests {
    use super::machine::*;
    use super::*;

    const START: u64 = 100_000_000;
    const TEN: u64 = 600_000;
    const OURS: isize = 7;
    const THEIRS: isize = 5;

    /// A PC on which nobody has touched anything since START.
    /// `aside`: what the engine does besides, about the wallpaper and the log.
    struct Pc { now: u64, m: Machine, seen: Seen, aside: Vec<Do>, warm: Vec<u64> }
    impl Pc {
        fn new() -> Pc { Pc::with(false, Seen { minutes: 10, ..Seen::default() }) }
        fn with(safe: bool, seen: Seen) -> Pc {
            let mut pc = Pc { now: START, m: Machine::new(safe, START), seen: Seen { input: START, front: THEIRS, ..seen }, aside: Vec::new(), warm: Vec::new() };
            assert_eq!(pc.step(Event::Look), []);
            pc
        }
        fn step(&mut self, e: Event) -> Vec<Do> {
            let mut out = self.m.step(self.now, &self.seen, e);
            if out.contains(&Do::Warm) { self.warm.push(self.now); }
            out.retain(|d| *d != Do::Warm);
            let (aside, out): (Vec<Do>, Vec<Do>) = out.into_iter().partition(|d| matches!(d, Do::Hush(_) | Do::Held(_)));
            self.aside.extend(aside);
            for d in &out {
                match d {
                    Do::Show => (self.seen.visible, self.seen.front) = (true, OURS),
                    Do::Destroy => (self.seen.exists, self.seen.visible) = (false, false),
                    _ => {}
                }
            }
            out
        }
        /// Lets time pass as the engine would, until something is to be done or `until`.
        fn run(&mut self, until: u64) -> Vec<Do> {
            while self.now < until {
                self.now = (self.now + self.m.wait(self.now)).min(until);
                let out = self.step(Event::Look);
                if !out.is_empty() { return out; }
            }
            Vec::new()
        }
        fn made(&mut self, turn: u32) -> Vec<Do> {
            self.seen.exists = true;
            self.step(Event::Made(turn, OURS))
        }
        /// On, by itself, ten minutes after START.
        fn on() -> Pc {
            let mut pc = Pc::new();
            assert_eq!(pc.run(START + 2 * TEN), [Do::Make(1)]);
            assert_eq!(pc.made(1), []);
            assert_eq!(pc.step(Event::Alive), [Do::Show, Do::Answer(true)]);
            pc
        }
        fn gone(&mut self) {
            let end = self.now + 1_000;
            while !self.m.is_off() && self.now < end { self.run(end); }
            assert!(self.m.is_off() && !self.seen.visible);
        }
    }

    #[test]
    fn it_starts_at_the_right_second() {
        let mut pc = Pc::new();
        assert_eq!(pc.run(START + TEN - 1), []);
        assert_eq!(pc.run(START + TEN), [Do::Make(1)]);
        let mut pc = Pc::new();
        pc.run(START + 300_000);
        pc.seen.input = pc.now; // a key in between
        assert_eq!(pc.run(START + 300_000 + TEN - 1), []);
        assert_eq!(pc.run(START + 300_000 + TEN), [Do::Make(1)]);
    }

    #[test]
    fn the_browser_starts_half_a_minute_before_the_clock() {
        let mut pc = Pc::new();
        assert_eq!(pc.run(START + TEN), [Do::Make(1)]);
        assert!(pc.warm.len() == 1 && (30_000..=WARM).contains(&(START + TEN - pc.warm[0])), "{:?}", pc.warm);
        // Somebody comes back in the last seconds: once more for the next time.
        let mut pc = Pc::new();
        pc.run(START + TEN - 10_000);
        pc.seen.input = pc.now;
        let due = pc.now + TEN;
        assert_eq!(pc.run(due), [Do::Make(1)]);
        assert!(pc.warm.len() == 2 && (30_000..=WARM).contains(&(due - pc.warm[1])), "{:?}", pc.warm);
        // Never when the clock does not come: switched off, a safe run, a film.
        for (safe, minutes, busy) in [(false, 0, false), (true, 10, false), (false, 10, true)] {
            let mut pc = Pc::with(safe, Seen { minutes, busy, why: "a film", ..Seen::default() });
            pc.run(START + 3 * TEN);
            assert!(pc.warm.is_empty(), "{safe}, {minutes}, {busy}: {:?}", pc.warm);
        }
    }

    /// The first page of a cold browser comes late, and the clock all the same. The lock screen does not wait so long: then Windows locks.
    #[test]
    fn the_clock_waits_for_a_slow_page_and_the_lock_does_not() {
        let mut pc = Pc::new();
        assert_eq!(pc.run(START + TEN), [Do::Make(1)]);
        pc.made(1);
        assert_eq!(pc.run(pc.now + 7_500), []);
        assert_eq!(pc.step(Event::Alive), [Do::Show, Do::Answer(true)]);
        assert_eq!((lock::LATE, PAGE), (4_000, 8_000));
    }

    #[test]
    fn while_nothing_is_on_the_thread_sleeps() {
        let mut pc = Pc::new();
        while pc.now < START + TEN - 20_000 {
            assert!((5_000..7_000).contains(&pc.m.wait(pc.now)));
            pc.now += 5_000;
            pc.step(Event::Look);
        }
        assert_eq!(pc.m.wait(pc.now), 1_000);
        pc.seen.minutes = 0;
        pc.step(Event::Look);
        assert_eq!(pc.m.wait(pc.now), NEVER, "switched off: only a message wakes it");
        assert_eq!(Pc::with(true, Seen { minutes: 10, ..Seen::default() }).m.wait(START), NEVER);
    }

    #[test]
    fn a_film_or_presentation_keeps_it_away_and_the_time_counts_from_its_end() {
        let mut pc = Pc::new();
        pc.seen.busy = true;
        assert_eq!(pc.run(START + 9 * TEN), []);
        assert!((5_000..7_000).contains(&pc.m.wait(pc.now)), "a long film is no reason to look every second");
        pc.seen.busy = false;
        let end = pc.now;
        assert_eq!(pc.run(end + TEN - 7_000), []);
        assert_eq!(pc.run(end + TEN + 60_000), [Do::Make(1)], "up to a minute late: the share must fall first");
        pc.made(1);
        pc.seen.busy = true; // it begins before the page is there
        assert_eq!(pc.step(Event::Alive), []);
        let from = pc.now;
        assert_eq!(pc.run(from + 60_000), [Do::Destroy], "never shown");
        pc.gone();
        assert_eq!(pc.run(from + 2 * TEN), []);
        // One busy look at the wrong moment only puts it off.
        let mut pc = Pc::new();
        pc.run(START + 2 * TEN);
        pc.made(1);
        pc.seen.busy = true;
        assert_eq!(pc.step(Event::Alive), []);
        pc.seen.busy = false;
        assert_eq!(pc.run(pc.now + 200), [Do::Show, Do::Answer(true)]);
    }

    #[test]
    fn never_over_a_lock_or_uac_and_not_right_after_it() {
        let mut pc = Pc::new();
        pc.seen.secure = true;
        assert_eq!(pc.run(START + 3 * TEN), []);
        assert_eq!(pc.step(Event::ByHand), [Do::Answer(false)]);
        pc.seen.secure = false; // a face unlocks without any input
        assert_eq!(pc.run(pc.now + TEN - 5_000), []);
    }

    #[test]
    fn a_safe_run_opens_it_only_by_hand_and_never_locks() {
        let mut pc = Pc::with(true, Seen { minutes: 10, locks: true, ..Seen::default() });
        assert_eq!(pc.run(START + 5 * TEN), []);
        assert_eq!(pc.step(Event::ByHand), [Do::Make(1)]);
        pc.made(1);
        assert_eq!(pc.step(Event::Alive), [Do::Show, Do::Answer(true)]);
        assert_eq!(pc.step(Event::End), [Do::Fade]);
        pc.gone();
    }

    #[test]
    fn the_page_ends_it() {
        let mut pc = Pc::on();
        assert_eq!(pc.run(pc.now + 20 * TEN), [], "it stays while nobody comes");
        assert_eq!(pc.step(Event::End), [Do::Fade]);
        let faded = pc.now;
        assert_eq!(pc.run(faded + FADE), [Do::Destroy]);
        assert_eq!(pc.now, faded + FADE);
        pc.gone();
        assert_eq!(pc.run(faded + TEN - 5_000), [], "ten new minutes, even if nobody touched anything");
    }

    #[test]
    fn the_engine_ends_it_when_the_page_does_not() {
        let mut pc = Pc::on();
        pc.run(pc.now + 5_000);
        pc.seen.input = pc.now;
        let at = pc.now;
        let out = pc.run(at + 10_000);
        assert!(matches!(out[..], [Do::Log(_), Do::Fade]), "{out:?}");
        assert!(pc.now - at <= ANSWER + 250, "{}", pc.now - at);
        pc.gone();
    }

    #[test]
    fn the_click_that_opened_it_does_not_close_it() {
        let mut pc = Pc::new();
        pc.step(Event::ByHand);
        pc.now += 400;
        pc.seen.input = pc.now;
        assert_eq!(pc.made(1), []);
        pc.step(Event::Alive);
        pc.now += 600;
        pc.seen.input = pc.now;
        assert_eq!(pc.run(pc.now + 60_000), []);
        pc.seen.input = pc.now;
        assert!(pc.run(pc.now + 2_000).contains(&Do::Fade));
    }

    #[test]
    fn input_before_the_page_is_ready_and_nothing_is_ever_seen() {
        let mut pc = Pc::new();
        pc.run(START + 2 * TEN);
        pc.now += 100;
        pc.seen.input = pc.now;
        assert_eq!(pc.step(Event::Look), [Do::Answer(true)]);
        assert_eq!(pc.step(Event::Alive), []);
        assert_eq!(pc.made(1), [Do::Destroy], "the window that comes too late");
        pc.gone();
        // The window was there, only the page was not.
        let mut pc = Pc::new();
        pc.run(START + 2 * TEN);
        pc.made(1);
        pc.now += 100;
        pc.seen.input = pc.now;
        assert_eq!(pc.step(Event::Look), [Do::Answer(true), Do::Destroy]);
        pc.gone();
    }

    #[test]
    fn a_dead_page_is_never_shown_and_not_tried_again_for_ten_minutes() {
        let mut pc = Pc::with(false, Seen { minutes: 1, ..Seen::default() });
        assert_eq!(pc.run(START + TEN), [Do::Make(1)]);
        pc.made(1);
        let made = pc.now;
        let out = pc.run(made + 20_000);
        assert!(matches!(out[..], [Do::Log(_), Do::Answer(false), Do::Destroy]), "{out:?}");
        assert!((PAGE..PAGE + 200).contains(&(pc.now - made)));
        let dead = pc.now;
        pc.gone();
        assert_eq!(pc.run(dead + REST - 1), []);
        assert_eq!(pc.run(dead + REST + 10_000), [Do::Make(2)]);
        assert!(pc.step(Event::Failed(2)).contains(&Do::Answer(false)), "no window at all");
        pc.gone();
        assert_eq!(pc.step(Event::ByHand), [Do::Make(3)], "but whoever asks gets it");
        let out = pc.run(pc.now + 60_000);
        assert!(matches!(out[..], [Do::Log(_), Do::Answer(false)]), "Windows never made the window: {out:?}");
    }

    #[test]
    fn with_the_lock_the_picture_stays_until_windows_has_locked() {
        let locking = || {
            let mut pc = Pc::on();
            pc.seen.locks = true;
            assert_eq!(pc.step(Event::End), [Do::Lock]);
            pc
        };
        let mut pc = locking();
        pc.now += 700;
        assert_eq!(pc.step(Event::Look), []);
        assert_eq!(pc.step(Event::Locked), [Do::Fade, Do::Destroy]);
        pc.gone();
        let mut pc = locking(); // Windows says nothing
        let at = pc.now;
        assert!(pc.run(at + 9_000).contains(&Do::Fade));
        assert!((LOCK..LOCK + 100).contains(&(pc.now - at)));
        pc.gone();
        let mut pc = locking(); // Windows refuses
        assert_eq!(pc.step(Event::NotLocked), [Do::Fade, Do::Unlocked]);
        pc.gone();
        let mut pc = locking(); // the PC falls asleep over it: the picture stays
        assert_eq!(pc.step(Event::Suspend), []);
        pc.now += TEN;
        pc.seen.secure = true;
        pc.seen.locked = true;
        assert_eq!(pc.step(Event::Resume), [Do::Fade, Do::Destroy]);
        pc.gone();
        let mut pc = locking(); // short sleeps: only the time awake counts
        for _ in 0..3 {
            pc.now += 1_900 + NAP;
            assert_eq!(pc.step(Event::Look), [], "asleep");
        }
        let at = pc.now;
        assert!(pc.run(at + 9_000).contains(&Do::Fade));
        assert!((LOCK..LOCK + 100).contains(&(pc.now - at)));
        pc.gone();
    }

    #[test]
    fn uac_or_ctrl_alt_del_over_it_do_not_take_it_away_without_the_lock() {
        let behind = || {
            let mut pc = Pc::on();
            pc.seen.locks = true;
            pc.seen.secure = true;
            assert_eq!(pc.step(Event::Look), [Do::Lock]);
            pc
        };
        let mut pc = behind(); // Windows locks from there
        pc.now += 500;
        pc.seen.locked = true;
        assert_eq!(pc.step(Event::Look), [Do::Fade, Do::Destroy]);
        pc.gone();
        let mut pc = behind(); // it refuses: once more when the user is back, and only that counts
        assert_eq!(pc.step(Event::NotLocked), []);
        assert_eq!(pc.run(pc.now + 30_000), []);
        pc.seen.secure = false;
        assert_eq!(pc.run(pc.now + 1_000), [Do::Lock]);
        assert_eq!(pc.run(pc.now + 1_000), []);
        assert_eq!(pc.step(Event::Locked), [Do::Fade, Do::Destroy]);
        pc.gone();
        let mut pc = behind(); // refused again: said
        pc.step(Event::NotLocked);
        pc.seen.secure = false;
        assert_eq!(pc.run(pc.now + 1_000), [Do::Lock]);
        assert_eq!(pc.step(Event::NotLocked), [Do::Fade, Do::Unlocked]);
        pc.gone();
        for (locked, ends) in [(true, 0), (false, 0), (false, 1), (false, 2)] { // it never ends: the picture goes after 60 s, and the user is told when it can be read
            let mut pc = behind();
            let at = pc.now;
            let out = pc.run(at + 2 * BEHIND);
            assert!(out.contains(&Do::Destroy) && !out.contains(&Do::Unlocked), "{out:?}");
            assert!((BEHIND..BEHIND + 200).contains(&(pc.now - at)), "{}", pc.now - at);
            pc.gone();
            assert_eq!(pc.run(pc.now + 30_000), []);
            if locked { pc.step(Event::Locked); }
            pc.seen.secure = false;
            if locked {
                assert_eq!(pc.run(pc.now + 10_000), []);
                continue;
            }
            // Asked a last time, and only what comes of that is said.
            let at = pc.now;
            assert_eq!(pc.run(at + 10_000), [Do::Lock]);
            assert!(pc.now - at <= machine::NEAR);
            match ends {
                0 => assert_eq!(pc.step(Event::Locked), []),
                1 => assert_eq!(pc.step(Event::NotLocked), [Do::Unlocked]),
                _ => {
                    assert_eq!(pc.run(pc.now + 10_000), [Do::Unlocked]);
                    assert!(pc.now - at <= machine::NEAR + LOCK + 200);
                }
            }
            assert_eq!(pc.run(pc.now + 10_000), [], "said once");
        }
        // Windows fails to name our own desktop now and then, and the lock never comes: the picture still goes.
        let mut pc = behind();
        let (at, mut asked) = (pc.now, 0);
        loop {
            pc.now += 50;
            pc.seen.secure = (pc.now - at) % 1_000 < 50;
            let out = pc.step(Event::Look);
            asked += out.iter().filter(|d| **d == Do::Lock).count();
            if out.contains(&Do::Destroy) || out.contains(&Do::Fade) { break; }
            assert!(pc.now - at < 10_000);
        }
        assert_eq!(asked, 3);
        // That screen went before the next look: asked again all the same.
        let mut pc = behind();
        pc.seen.secure = false;
        assert_eq!(pc.run(pc.now + 100), [Do::Lock]);
        let mut pc = Pc::on(); // UAC as a window among the others: our picture would lie over it
        (pc.seen.locks, pc.seen.secure, pc.seen.prompt) = (true, true, true);
        assert_eq!(pc.step(Event::Look), [Do::Lock]);
        let at = pc.now;
        assert!(pc.run(at + 9_000).contains(&Do::Destroy) && pc.now - at < LOCK + 100);
        let mut pc = behind(); // Mac_into_pc ends meanwhile: nobody waits for 60 s
        pc.step(Event::Quit);
        let at = pc.now;
        assert!(pc.run(at + 9_000).contains(&Do::Destroy) && pc.now - at < LOCK + 200, "{}", pc.now - at);
    }

    #[test]
    fn locked_while_it_is_on() {
        let mut pc = Pc::on();
        pc.seen.locks = true;
        assert_eq!(pc.step(Event::Locked), [Do::Fade, Do::Destroy], "locked already, so not once more");
        pc.gone();
        let mut pc = Pc::on();
        pc.seen.secure = true; // the message was lost
        assert_eq!(pc.step(Event::Look), [Do::Fade, Do::Destroy]);
        pc.gone();
    }

    #[test]
    fn sleep_and_waking_up_end_it() {
        for (e, locks) in [(Event::Suspend, false), (Event::Resume, false), (Event::Suspend, true), (Event::Resume, true)] {
            let mut pc = Pc::on();
            pc.seen.locks = locks;
            let out = pc.step(e);
            assert_eq!(out.contains(&Do::Lock), locks);
            assert_eq!(out.contains(&Do::Fade), !locks, "{e:?}");
            if locks { pc.step(Event::Locked); }
            pc.gone();
        }
    }

    #[test]
    fn the_clock_jumps() {
        let mut pc = Pc::on();
        pc.now += 8 * 3_600_000; // slept, and nobody told us
        assert_eq!(pc.step(Event::Look), [Do::Fade, Do::Destroy]);
        pc.gone();
        let mut pc = Pc::on();
        pc.now -= TEN;
        assert!(pc.step(Event::Look).contains(&Do::Fade), "backwards");
        pc.gone();
        let mut pc = Pc::new();
        pc.now += 8 * 3_600_000;
        assert_eq!(pc.step(Event::Look), [], "not in the face of somebody who has just opened the lid");
        assert_eq!(pc.run(pc.now + TEN - 5_000), []);
        let mut pc = Pc::new();
        pc.now -= 50_000_000;
        pc.seen.input = pc.now;
        pc.step(Event::Look);
        let from = pc.now;
        assert_eq!(pc.run(from + TEN), [Do::Make(1)]);
        assert_eq!(pc.now, from + TEN);
    }

    #[test]
    fn set_to_never_while_it_is_on() {
        let mut pc = Pc::on();
        pc.seen.minutes = 0;
        assert_eq!(pc.step(Event::Look), [Do::Fade]);
        pc.gone();
        assert_eq!(pc.run(pc.now + 9 * TEN), []);
        // By hand it opens and stays all the same.
        pc.step(Event::ByHand);
        pc.made(2);
        assert_eq!(pc.step(Event::Alive), [Do::Show, Do::Answer(true)]);
        assert_eq!(pc.run(pc.now + 60_000), []);
    }

    #[test]
    fn asked_for_again_while_it_goes() {
        let mut pc = Pc::on();
        assert_eq!(pc.step(Event::ByHand), [Do::Answer(true)], "it is on");
        pc.step(Event::End);
        assert_eq!(pc.step(Event::ByHand), []);
        assert_eq!(pc.run(pc.now + 1_000), [Do::Destroy]);
        pc.seen.exists = true; // it takes a moment
        pc.now += 100;
        assert_eq!(pc.step(Event::Look), []);
        pc.seen.exists = false;
        assert_eq!(pc.run(pc.now + 1_000), [Do::Make(2)], "only after the old window is gone");
        assert_eq!(pc.made(1), [Do::Destroy], "a window of the last time");
        pc.made(2);
        assert_eq!(pc.step(Event::Alive), [Do::Show, Do::Answer(true)]);
    }

    #[test]
    fn another_program_in_front_ends_it_but_not_the_one_that_kept_the_focus() {
        let mut pc = Pc::on();
        pc.seen.front = THEIRS; // Windows did not give us the focus
        assert_eq!(pc.run(pc.now + 60_000), []);
        pc.seen.front = 99;
        let at = pc.now;
        assert_eq!(pc.run(at + 5_000), [Do::Fade]);
        assert!(pc.now - at <= 500);
        let mut pc = Pc::on();
        pc.run(pc.now + 1_000);
        pc.seen.front = 99; // only for a moment
        pc.now += 50;
        assert_eq!(pc.step(Event::Look), []);
        pc.seen.front = 0;
        pc.now += 250;
        assert_eq!(pc.step(Event::Look), []);
        pc.seen.front = OURS;
        assert_eq!(pc.run(pc.now + 60_000), []);
        pc.seen.front = THEIRS; // we had it, and it was taken from us
        assert_eq!(pc.run(pc.now + 5_000), [Do::Fade]);
    }

    #[test]
    fn a_window_that_does_not_go_is_asked_again_and_then_mac_into_pc_ends() {
        let mut m = Machine::new(false, START);
        let mut seen = Seen { input: START, front: THEIRS, ..Seen::default() };
        m.step(START, &seen, Event::ByHand);
        (seen.exists, seen.visible) = (true, true);
        m.step(START, &seen, Event::Made(1, OURS));
        m.step(START, &seen, Event::Alive);
        m.step(START, &seen, Event::End);
        let (mut now, mut destroyed, mut abandoned) = (START, 0, None);
        while now < START + 12_000 && abandoned.is_none() {
            now += m.wait(now);
            for d in m.step(now, &seen, Event::Look) {
                match d {
                    Do::Destroy => destroyed += 1,
                    Do::Abandon => abandoned = Some(now),
                    _ => {}
                }
            }
        }
        assert!(destroyed >= 6, "{destroyed}");
        assert!(abandoned.is_some_and(|t| t <= START + FADE + STUCK + 100), "{abandoned:?}");
        // A PC that slept in between has not hung.
        let mut m = Machine::new(false, START);
        m.step(START, &seen, Event::ByHand);
        m.step(START, &seen, Event::Made(1, OURS));
        m.step(START, &seen, Event::Suspend);
        assert_eq!(m.step(START + TEN, &seen, Event::Look), [Do::Destroy]);
    }

    #[test]
    fn a_short_sleep_while_it_goes_is_no_reason_to_end_mac_into_pc() {
        for (first, gap) in [(Event::Look, 7_000), (Event::Resume, 10_000), (Event::Look, 29_000), (Event::Resume, 31_000), (Event::Resume, 1_500)] {
            let mut m = Machine::new(false, START);
            let seen = Seen { input: START, front: THEIRS, exists: true, visible: true, ..Seen::default() };
            for e in [Event::ByHand, Event::Made(1, OURS), Event::Alive, Event::Suspend] { m.step(START, &seen, e); }
            // Two sleeps, one after the other, and in between it is awake for a moment.
            assert!(!m.step(START + gap, &seen, first).contains(&Do::Abandon), "{gap}");
            assert!(!m.step(START + gap + 100, &seen, Event::Suspend).contains(&Do::Abandon));
            let woke = START + 2 * gap + 100;
            assert!(!m.step(woke, &seen, first).contains(&Do::Abandon), "{gap}");
            let mut now = woke;
            let all: Vec<Do> = std::iter::from_fn(|| (now < woke + STUCK + 200).then(|| { now += 100; m.step(now, &seen, Event::Look) })).flatten().collect();
            assert!(all.contains(&Do::Abandon), "awake and still there: {gap}");
        }
    }

    #[test]
    fn quitting_takes_it_away_in_every_phase() {
        let mut pc = Pc::on();
        assert_eq!(pc.step(Event::Quit), [Do::Answer(false), Do::Fade, Do::Destroy]);
        assert!(!pc.m.is_closed(), "it looks once more whether the window is gone");
        assert_eq!(pc.step(Event::ByHand), [Do::Answer(false)]);
        assert!(pc.m.is_closed());
        let mut pc = Pc::new();
        pc.step(Event::ByHand);
        pc.step(Event::Quit);
        pc.step(Event::Look);
        assert!(pc.m.is_closed());
        assert_eq!(pc.made(1), [Do::Destroy], "it was still being made");
        let mut pc = Pc::new();
        pc.step(Event::Quit);
        assert!(pc.m.is_closed(), "nothing was on");
    }

    #[test]
    fn quitting_with_the_lock_leaves_the_picture_until_the_pc_is_locked() {
        for (locked, most) in [(true, 0), (false, LOCK + 100)] {
            let mut pc = Pc::on();
            pc.seen.locks = true;
            assert_eq!(pc.step(Event::Quit), [Do::Answer(false), Do::Lock]);
            pc.now += 300;
            assert_eq!(pc.step(Event::Look), []);
            let at = pc.now;
            let out = if locked { pc.step(Event::Locked) } else { pc.run(at + 9_000) };
            assert!(out.contains(&Do::Destroy) && pc.now - at <= most, "{out:?}");
            pc.step(Event::Look);
            assert!(pc.m.is_closed());
        }
    }

    #[test]
    fn a_window_that_stays_after_quitting_ends_the_process() {
        for before in [None, Some(Event::End)] {
            let mut m = Machine::new(false, START);
            let seen = Seen { input: START, front: THEIRS, exists: true, visible: true, ..Seen::default() };
            for e in [Event::ByHand, Event::Made(1, OURS), Event::Alive].into_iter().chain(before) { m.step(START, &seen, e); }
            m.step(START, &seen, Event::Quit);
            let mut now = START;
            while !m.step(now, &seen, Event::Look).contains(&Do::Abandon) {
                now += m.wait(now);
                assert!(now <= START + STUCK_LEAVING + 200, "still there");
            }
        }
    }

    /// Three hours in which nobody touches anything. `f`: is something said to play in this look? `own`: our wallpaper is a film.
    /// Someone ends the clock a minute after it came. How long after its time it came, each time.
    fn comes(minutes: u32, own: bool, f: &mut dyn FnMut(u64) -> bool) -> Vec<u64> {
        let mut pc = Pc::with(false, Seen { minutes, ..Seen::default() });
        let (mut still, mut from, mut out) = (None, START, Vec::new());
        while pc.now < START + 18 * TEN {
            pc.now += pc.m.wait(pc.now);
            let real = f(pc.now);
            let ours = own && still.is_none_or(|at| pc.now - at < 700);
            (pc.seen.busy, pc.seen.film) = (real || ours, own && (real || ours));
            let done = pc.step(Event::Look);
            for d in pc.aside.drain(..) { if let Do::Hush(on) = d { still = on.then_some(pc.now); } }
            if let [Do::Make(turn)] = done[..] {
                out.push(pc.now - from - u64::from(minutes) * 60_000);
                pc.seen.busy = false;
                pc.made(turn);
                pc.step(Event::Alive);
                pc.now += 60_000;
                (still, from) = (None, pc.now);
                pc.step(Event::End);
                pc.gone();
                pc.seen.front = THEIRS;
                pc.aside.clear();
            }
        }
        out
    }

    fn chance(seed: u64) -> impl FnMut(u64) -> bool {
        let mut r = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        move |percent| {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            (r >> 11) % 100 < percent
        }
    }

    #[test]
    fn a_film_whose_signal_drops_out_is_never_covered() {
        for (minutes, own) in [(2, false), (10, false), (2, true), (10, true)] {
            for missing in [0, 5, 10, 20] {
                for seed in 1..=200 {
                    let mut r = chance(seed);
                    assert_eq!(comes(minutes, own, &mut |_| !r(missing)), Vec::<u64>::new(), "{missing} %, {minutes} min, own film {own}, {seed}");
                }
            }
            for every in [10_000, 15_000, 30_000] {
                for shift in 0..50 {
                    assert_eq!(comes(minutes, own, &mut |t| (t + shift * 300) % every >= 1_000), Vec::<u64>::new(), "{every}, {minutes} min, own film {own}, {shift}");
                }
            }
            for n in [3, 4, 5, 8] {
                let mut look = 0;
                assert_eq!(comes(minutes, own, &mut |_| { look += 1; look % n != 0 }), Vec::<u64>::new(), "every {n}. look, {minutes} min, own film {own}");
            }
        }
    }

    #[test]
    fn flickering_signals_do_not_keep_it_away() {
        // As measured on a PC that nobody used, one look a second: 2 and 3 are "display on", 16 of 75. (Windows also said "busy" in 38
        // of 75, but only the desktop filled the screen, see `idle::playing`.)
        const LOOKS: &[u8; 75] = b"000000000000111110000000220002000020002200022100221002300033000110001300002";
        assert_eq!(LOOKS.iter().filter(|b| **b >= b'2').count(), 16);
        for (minutes, own) in [(2, false), (10, false), (2, true), (10, true)] {
            for in_order in [false, true] {
                let mut late = [0; 3];
                for seed in 1..=200u64 {
                    let mut r = chance(seed);
                    let times = comes(minutes, own, &mut |t| if in_order { LOOKS[((t + seed * 373) / 1_000 % 75) as usize] >= b'2' } else { r(22) });
                    for (k, late) in late.iter_mut().enumerate() {
                        if times.get(k).is_none_or(|t| *t > 120_000) { *late += 1; }
                    }
                }
                assert!(late.iter().all(|n| *n <= 10), "{late:?} of 200 later than 2 minutes, {minutes} min, own film {own}, in order {in_order}");
            }
        }
        // Rare ones do not count at all.
        assert!(comes(10, false, &mut |t| t % 540_000 < 7_000).len() >= 15);
    }

    #[test]
    fn it_says_once_why_it_waits() {
        let mut pc = Pc::with(false, Seen { minutes: 10, busy: true, why: "a film", ..Seen::default() });
        assert_eq!(pc.run(START + 5 * TEN), []);
        assert_eq!(pc.aside, [Do::Held(Hold { why: "a film", share: 100 })]);
        pc.seen.input = pc.now;
        pc.run(pc.now + 5 * TEN);
        assert_eq!(pc.aside.len(), 2, "somebody was here, and it is held back once more");
    }

    #[test]
    fn a_film_as_our_own_wallpaper_does_not_keep_it_away() {
        // The page of the wallpaper keeps the display on for as long as it plays.
        let mut pc = Pc::with(false, Seen { minutes: 10, ..Seen::default() });
        let (mut still, mut hushed) = (None, 0);
        while pc.now < START + 2 * TEN && pc.m.is_off() {
            pc.now += pc.m.wait(pc.now);
            pc.seen.busy = still.is_none_or(|at| pc.now - at < 1_500); // Windows hears of it a little later
            pc.seen.film = pc.seen.busy;
            pc.step(Event::Look);
            for d in pc.aside.drain(..) {
                if let Do::Hush(on) = d {
                    still = on.then_some(pc.now);
                    hushed += 1;
                }
            }
        }
        assert_eq!((pc.now, hushed), (START + TEN, 1), "at the right second");
        // A real film besides: it does not come, and the wallpaper goes on.
        let mut pc = Pc::with(false, Seen { minutes: 10, busy: true, film: true, ..Seen::default() });
        assert_eq!(pc.run(START + TEN - AHEAD_FILM - 7_000), []);
        assert_eq!(pc.aside, []);
        assert_eq!(pc.run(START + TEN + 60_000), []);
        assert_eq!(pc.aside, [Do::Hush(true), Do::Hush(false)], "known as a film before the time is up");
        assert_eq!(pc.run(START + 2 * TEN), []);
        assert_eq!(pc.aside[2..], [Do::Hush(true), Do::Held(Hold { why: "", share: 100 }), Do::Hush(false)]);
        // Somebody comes back in the last seconds.
        let mut pc = Pc::new();
        pc.run(START + TEN - 1_000);
        assert_eq!(pc.aside, [Do::Hush(true)]);
        pc.seen.input = pc.now;
        pc.step(Event::Look);
        assert_eq!(pc.aside, [Do::Hush(true), Do::Hush(false)]);
        // It goes on when the clock goes.
        let mut pc = Pc::on();
        pc.step(Event::End);
        assert_eq!(pc.aside, [Do::Hush(true), Do::Hush(false)]);
    }

    #[test]
    fn when_windows_does_not_answer_it_does_not_open_but_closes() {
        let mut pc = Pc::with(false, Seen { minutes: 10, silent: true, ..Seen::default() });
        assert_eq!(pc.run(START + 3 * TEN), []);
        assert_eq!(pc.aside, [Do::Hush(true), Do::Held(Hold { why: "Windows does not answer", share: 0 }), Do::Hush(false)]);
        assert!((5_000..7_000).contains(&pc.m.wait(pc.now)));
        pc.seen.silent = false;
        assert_eq!(pc.run(pc.now + 45_000), [Do::Make(1)]);
        let mut pc = Pc::on();
        pc.seen.silent = true;
        assert_eq!(pc.run(pc.now + 60_000), []);
        pc.seen.input = pc.now;
        assert!(pc.run(pc.now + 1_500).contains(&Do::Fade));
    }

    #[test]
    fn a_question_that_hangs_costs_one_thread_and_no_time() {
        use std::sync::atomic::AtomicU32;
        static CALLS: AtomicU32 = AtomicU32::new(0);
        let calm = Said::default();
        let mut a = Asker::new(move |_| { CALLS.fetch_add(1, SeqCst); calm });
        assert_eq!(a.ask(true, Duration::from_secs(5)), Some(calm));
        let (go, wait) = channel::<()>();
        let mut a = Asker::new(move |_| {
            CALLS.fetch_add(1, SeqCst);
            let _ = wait.recv();
            Said { secure: true, prompt: true, ..Said::default() }
        });
        let began = Instant::now();
        for _ in 0..5 { assert_eq!(a.ask(false, Duration::from_millis(20)), None); }
        assert!(began.elapsed() < Duration::from_secs(1));
        assert_eq!(CALLS.load(SeqCst), 2, "asked once, not five times");
        std::thread::sleep(Asker::FRESH);
        drop(go);
        assert_eq!(a.ask(true, Duration::from_secs(5)).map(|s| s.secure), Some(true));
        assert_eq!(CALLS.load(SeqCst), 3, "the old answer says nothing about now");
        let mut a = Asker::new(|_| panic!("inside"));
        assert_eq!(a.ask(true, Duration::from_secs(5)), Some(Said { secure: true, prompt: true, ..Said::default() }), "nothing opens");
    }

    /// Hundred thousand made-up afternoons: windows late or never, pages dead, messages lost or twice, clocks jumping.
    /// Whatever happens, the picture is gone a few seconds after input.
    #[test]
    fn whatever_happens_it_is_never_left_on_after_input() {
        const MOST: u64 = ANSWER + LOCK + FADE + 1_000;
        // With the lock it may stay behind UAC or Ctrl+Alt+Del, where nobody sees it, but not for ever.
        const LONGEST: u64 = BEHIND + 3 * MOST;
        let (mut shown, mut by_engine) = (0u32, 0u32);
        for seed in 1..=100_000u64 {
            let mut r = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
            let mut dice = move |n: u64| {
                r ^= r << 13;
                r ^= r >> 7;
                r ^= r << 17;
                (r >> 11) % n
            };
            let mut pc = Pc::with(dice(8) == 0, Seen { minutes: dice(3) as u32, locks: dice(2) == 0, ..Seen::default() });
            let page_ends = dice(2) == 0;
            // What is under way, and when the window will be gone.
            let mut coming: Vec<(u64, Event)> = Vec::new();
            let (mut destroyed, mut excused, mut must_be_gone) = (None::<u64>, 0, None::<u64>);
            let mut at_last = None::<u64>;
            for _ in 0..300 {
                let mut event = Event::Look;
                match dice(30) {
                    0 => {
                        pc.seen.input = pc.now;
                        if pc.seen.visible && page_ends { event = Event::End; }
                        if pc.seen.visible && pc.now > excused {
                            must_be_gone.get_or_insert(pc.now + MOST);
                            at_last.get_or_insert(pc.now + LONGEST);
                        }
                    }
                    1 => event = Event::ByHand,
                    2 => event = [Event::Locked, Event::NotLocked, Event::Suspend, Event::Resume, Event::End, Event::Alive][dice(6) as usize],
                    3 => (pc.seen.busy, pc.seen.film, pc.seen.silent) = (dice(4) == 0, dice(2) == 0, dice(6) == 0),
                    4 | 5 => {
                        pc.seen.secure = dice(6) == 0;
                        pc.seen.locked = pc.seen.secure && dice(2) == 0;
                        pc.seen.prompt = pc.seen.secure && !pc.seen.locked && dice(3) == 0;
                    }
                    6 => pc.seen.minutes = dice(3) as u32,
                    7 => pc.seen.front = [0, OURS, THEIRS, 99][dice(4) as usize],
                    8 if dice(5) == 0 => {
                        let jump = dice(1_000_000);
                        if dice(4) == 0 { pc.now -= jump } else { pc.now += jump }
                        if must_be_gone.is_some() { (must_be_gone, at_last) = (Some(pc.now + MOST), Some(pc.now + LONGEST)); }
                        pc.seen.input = pc.seen.input.min(pc.now);
                        excused = excused.min(pc.now + TAIL);
                        destroyed = destroyed.map(|t| t.min(pc.now + 400)); // the window does not know the time
                    }
                    _ => {
                        let wait = pc.m.wait(pc.now).min(120_000);
                        pc.now += if dice(3) == 0 { dice(wait) } else { wait };
                    }
                }
                if event == Event::Look {
                    let next = (0..coming.len()).filter(|i| coming[*i].0 <= pc.now).min_by_key(|i| coming[*i].0);
                    if let Some(i) = next { event = coming.remove(i).1; }
                }
                if destroyed.is_some_and(|t| t <= pc.now) { (destroyed, pc.seen.exists, pc.seen.visible) = (None, false, false); }
                if let Event::Made(..) = event { (pc.seen.exists, destroyed) = (true, None); }
                for d in pc.m.step(pc.now, &pc.seen, event) {
                    match d {
                        Do::Make(turn) => {
                            // Only one window can have the name: a new one waits for whatever is still being made.
                            let last = coming.iter().filter(|c| matches!(c.1, Event::Made(..))).map(|c| c.0).max().unwrap_or(0);
                            let made = pc.now.max(last + 500) + dice(3_000);
                            if dice(12) != 0 { coming.push((made, if dice(12) == 0 { Event::Failed(turn) } else { Event::Made(turn, OURS) })); }
                            if dice(6) != 0 { coming.push((made + dice(4_000), Event::Alive)); }
                        }
                        Do::Show => {
                            shown += 1;
                            assert!(pc.seen.exists && !pc.seen.secure && !pc.seen.visible, "seed {seed}");
                            (pc.seen.visible, excused) = (true, pc.now + TAIL);
                            if dice(3) != 0 { pc.seen.front = OURS; }
                        }
                        Do::Lock => if dice(2) == 0 { coming.push((pc.now + dice(1_500), Event::Locked)); },
                        Do::Destroy => destroyed = destroyed.or(Some(pc.now + dice(400))),
                        Do::Log(t) => by_engine += u32::from(t.contains("by itself")),
                        Do::Abandon => panic!("seed {seed}: every window goes here"),
                        _ => {}
                    }
                }
                let behind = pc.seen.locks && pc.seen.secure && !pc.seen.locked && !pc.seen.prompt;
                if behind && must_be_gone.is_some() { must_be_gone = Some(pc.now + MOST); }
                if !pc.seen.visible { (must_be_gone, at_last) = (None, None); }
                assert!(at_last.is_none_or(|t| pc.now <= t), "seed {seed}: for ever behind UAC");
                assert!(must_be_gone.is_none_or(|t| pc.now <= t), "seed {seed}: still there after input");
            }
            // Then the user comes back and moves the mouse. No page, no message from Windows.
            pc.now += TAIL + 1;
            pc.seen.input = pc.now;
            (pc.seen.secure, pc.seen.locked, pc.seen.prompt) = (false, false, false);
            let end = pc.now + MOST;
            while pc.now < end {
                if destroyed.is_some_and(|t| t <= pc.now) { (destroyed, pc.seen.exists, pc.seen.visible) = (None, false, false); }
                for d in pc.m.step(pc.now, &pc.seen, Event::Look) {
                    if d == Do::Destroy { destroyed = destroyed.or(Some(pc.now + dice(400))); }
                }
                pc.now += pc.m.wait(pc.now).min(end - pc.now).max(1);
            }
            assert!(!pc.seen.visible, "seed {seed}: left before the picture");
        }
        assert!(shown > 30_000 && by_engine > 1_000, "the test must really test: {shown} {by_engine}");
    }

    /// Whoever asks for a lock gets one, ours or that of Windows, or hears that there is none.
    #[test]
    fn a_wish_to_lock_ends_in_a_lock() {
        let ask = |live, safe, comes: bool, windows: Result<(), String>| {
            let asked = std::cell::Cell::new((false, false));
            let done = which_lock(live, safe, || { asked.set((true, asked.get().1)); comes }, || { asked.set((asked.get().0, true)); windows });
            (done.is_ok(), asked.get())
        };
        let no = || Err("Access is denied. (0x80070005)".to_string());
        assert_eq!(ask(true, false, true, no()), (true, (true, false)), "ours");
        assert_eq!(ask(true, false, false, Ok(())), (true, (true, true)), "ours did not come");
        assert_eq!(ask(false, false, true, Ok(())), (true, (false, true)), "switched off");
        assert_eq!(ask(false, false, true, no()), (false, (false, true)), "said");
        for live in [true, false] {
            assert_eq!(ask(live, true, true, Ok(())), (true, (true, false)));
            assert_eq!(ask(live, true, false, Ok(())), (false, (true, false)), "a safe run never asks Windows");
        }
    }

    /// The names that the page reads, as in CONTRACT.md.
    #[test]
    fn what_the_page_of_the_lock_screen_hears() {
        let state = State {
            on: true, name: "Sam".into(), locks: false, battery: Some(82), charging: false, scene: "scene:bay".into(), v: 1, locale: "en-IN".into(), mode: "lock", ask: "refused",
            here: true, picture: None, music: true, notes: vec![crate::notes::Count { app: "Chat".into(), app_id: "chat.id".into(), count: 3 }], safe: false, stuck: false, hello: false, at: Some(12.5), hour: None,
        };
        let json = serde_json::to_value(&state).unwrap();
        for (key, value) in [("mode", "lock".into()), ("ask", "refused".into()), ("here", true.into()), ("picture", Value::Null), ("music", true.into()), ("hello", false.into()), ("at", 12.5.into()), ("hour", Value::Null)] {
            assert_eq!(json.get(key), Some(&value), "{key}");
        }
        assert_eq!(json["notes"], serde_json::json!([{ "app": "Chat", "app_id": "chat.id", "count": 3 }]));
        let s = crate::settings::Settings::default();
        assert_eq!((s.lock_live, s.lock_here, s.lock_music, s.lock_notes, s.wallpaper_rest), (true, false, true, true, false));
    }

    #[test]
    fn nothing_here_reaches_windows_and_no_word_of_a_page_opens() {
        assert!(hands(false).lock as usize == NOBODY.lock as usize && (hands(true).lock)().is_err());
        assert_eq!((hands(false).ask)(0), Reply::Missing);
        for word in ["key", "windows", "fine", "alive"] { assert!(!matches!(said(word), None | Some(Event::Verified(_) | Event::Locked | Event::End)), "{word}"); }
        for word in ["", "verified", "Verified(1)", "locked", "unlock", "end"] { assert_eq!(said(word), None, "{word}"); }
    }

    #[test]
    fn a_rule_against_locking_is_seen_before_anything_is_covered() {
        let rule = |user: Option<u32>, pc: Option<u32>| rule_set(|hive| if hive == HKEY_CURRENT_USER { user } else { pc });
        assert!(rule(Some(1), None) && rule(None, Some(1)) && rule(Some(0), Some(1)));
        assert!(!rule(None, None) && !rule(Some(0), Some(0)));
        never_locks(); // only reads
        assert!(NEVER_LOCKS.len() < 90 && NEVER_LOCKS.ends_with('.'));
    }

    #[test]
    fn windows_hello_is_asked_again_and_an_answer_that_fails_says_nothing() {
        let hello = AtomicBool::new(true);
        for (said, knows) in [(None, true), (Some(false), false), (None, false), (Some(true), true)] {
            learn(&hello, said);
            assert_eq!(hello.load(SeqCst), knows, "{said:?}");
        }
    }

    #[test]
    fn what_windows_says_about_the_session() {
        assert_eq!(told(WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK as usize), Some(Event::Locked));
        assert_eq!(told(WM_WTSSESSION_CHANGE, WTS_REMOTE_DISCONNECT as usize), Some(Event::Lost));
        assert_eq!(told(WM_QUERYENDSESSION, 0), Some(Event::Lost), "signing out can still be stopped by an unsaved document");
        assert_eq!((told(WM_POWERBROADCAST, PBT_APMSUSPEND as usize), told(WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC as usize)), (Some(Event::Suspend), Some(Event::Resume)));
        for (msg, wp) in [(WM_WTSSESSION_CHANGE, 8), (WM_POWERBROADCAST, 10), (WM_MOUSEMOVE, WTS_SESSION_LOCK as usize)] { assert_eq!(told(msg, wp), None); }
    }

    #[test]
    fn every_monitor_needs_its_own_cover() {
        let at = |x: i32, w: i32| Rect { x, y: 0, w, h: 1080 };
        let (a, b, c) = (at(0, 1920), at(1920, 1280), at(-1280, 1280));
        assert!(fits(&[a], Some(a), &[]) && fits(&[a, b, c], Some(a), &[c, b]));
        assert!(!fits(&[a, b], Some(a), &[]), "one that came");
        assert!(!fits(&[a, at(1920, 2560)], Some(a), &[b]), "one that grew");
        assert!(!fits(&[a, b, c], Some(a), &[b]), "one that Windows did not make");
        assert!(!fits(&[a, b], None, &[b]) && fits(&[a, b], None, &[b, a]), "with black behind our own window the first counts too");
        assert!(fits(&[a], Some(a), &[b]), "one that went leaves nothing open");
    }

    /// The clock covers nothing: a message may show over it, as before.
    #[test]
    fn only_the_lock_screen_covers() {
        let is = |shown, as_lock| {
            SHOWN.store(shown, SeqCst);
            lock(&SHOWS).lock = as_lock;
            covers()
        };
        assert_eq!([is(true, true), is(true, false), is(false, true), is(false, false)], [true, false, false, false]);
        is(true, true);
        assert!(crate::notes::quiet(), "no banner of ours comes up over it");
        is(false, false);
    }

    #[test]
    fn what_is_due_by_the_clock() {
        let mut at = Instant::now();
        assert!(!due(&mut at, Duration::from_secs(60)));
        assert!(due(&mut at, Duration::ZERO) && at.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn the_wallpaper_is_what_is_on_the_desktop() {
        assert_eq!(scene_of("wallpaper", ""), "wallpaper");
        assert_eq!(scene_of("wallpaper", "scene:bay"), "scene:bay");
        assert_eq!(scene_of("wallpaper", "C:\\a.mp4"), "wallpaper");
        assert_eq!(scene_of("scene:silk", "scene:bay"), "scene:silk");
    }

    #[test]
    fn what_can_be_on_the_lock_screen() {
        let (windows, still) = (|| Some("C:\\w.jpg".to_string()), || Some(vec![1]));
        assert_eq!(picture_for("", windows(), still()), Ok(Picture::File("C:\\w.jpg".into())));
        for moving in ["scene:bay", "C:\\film.mp4"] { assert_eq!(picture_for(moving, windows(), still()), Ok(Picture::Content(vec![1]))); }
        let file = std::env::temp_dir().join(format!("mac_into_pc-saver-{}.JPG", std::process::id()));
        std::fs::write(&file, b"x").unwrap();
        let path = file.to_string_lossy().into_owned();
        assert_eq!(picture_for(&path.replace('\\', "/"), None, None), Ok(Picture::File(path.replace('/', "\\"))));
        std::fs::remove_file(&file).unwrap();
        for setting in ["", "scene:bay", "C:\\film.mp4", &path] {
            let e = picture_for(setting, None, None).unwrap_err();
            assert!(e.chars().count() < 90 && e.ends_with('.'), "{e}");
        }
        for e in [UNREADABLE, NOT_TAKEN, FORBIDDEN, LATE, NOT_OPENED, NOT_LOCKED] { assert!(e.len() < 90 && e.ends_with('.')); }
    }

    #[test]
    fn a_picture_in_memory_can_be_read_from_its_start() {
        let stream = in_memory(&[7; 1000]).unwrap();
        assert_eq!((stream.Size(), stream.Position()), (Ok(1000), Ok(0)));
    }

    #[test]
    fn the_region_is_known() {
        let r = region();
        assert!(r.len() >= 2 && r.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'), "{r}");
    }

    #[test]
    fn this_pc_has_a_user_and_a_monitor() {
        assert!(account_name().is_some_and(|n| !n.contains('\0')));
        assert!(display_name().is_none_or(|n| !n.is_empty()));
        assert!(!monitors().is_empty() && vt_win::primary_monitor().0.w > 0);
    }

    // ---------- the wiring of the lock screen ----------
    #[test]
    fn a_rule_of_windows_is_looked_at_before_anything_else() {
        let ask = |never: bool, live, safe| {
            let done = std::cell::RefCell::new(Vec::new());
            let said = lock_unless(|| { done.borrow_mut().push("rule"); never }, live, safe, || { done.borrow_mut().push("ours"); true }, || { done.borrow_mut().push("windows"); Ok(()) });
            (said, done.into_inner())
        };
        for live in [true, false] {
            assert_eq!(ask(true, live, false), (Err(NEVER_LOCKS.into()), vec!["rule"]), "nothing is covered");
            assert_eq!(ask(true, live, true), (Ok(()), vec!["ours"]), "a safe run locks nothing anyway");
        }
        assert_eq!(ask(false, true, false), (Ok(()), vec!["rule", "ours"]));
        assert_eq!(ask(false, false, false), (Ok(()), vec!["rule", "windows"]));
    }

    #[test]
    fn what_one_look_says_about_the_lock_screen() {
        let all = Raw { here: true, exists: true, visible: true, stands: true, question: true, bare: true, gap: true, plays_film: true, typed: 77, front: 9, ..Raw::default() };
        let s = all.seen();
        assert!(s.question && s.bare && s.gap && s.plays_film && s.here && s.exists && s.visible);
        assert_eq!((s.typed, s.front), (77, 9));
        let s = Raw { stands: false, ..all }.seen();
        assert!(!(s.question || s.bare || s.gap || s.plays_film) && s.typed == 0, "the clock has nothing to do with these");
        assert!(!Raw { safe: true, ..all }.seen().bare, "a safe run has no hook and no helper");
        let none = Raw { stands: true, ..Raw::default() }.seen();
        assert!(!(none.question || none.bare || none.gap || none.plays_film) && none.typed == 0);
        // Windows does not answer: then only the desktop that has the input is known.
        for other in [false, true] {
            let s = Raw { other, ..all }.seen();
            assert_eq!((s.silent, s.secure, s.locked, s.prompt), (true, other, false, false));
            let s = Raw { other, said: Some(Said { secure: true, locked: true, prompt: false, plays: Some(Plays::Display) }), film: true, ..all }.seen();
            assert_eq!((s.silent, s.secure, s.locked, s.busy, s.film), (false, true, true, true, true));
        }
        let s = Raw { film: true, said: Some(Said { plays: Some(Plays::Covered), ..Said::default() }), ..all }.seen();
        assert!(s.busy && !s.film && !s.secure && !s.why.is_empty());
    }

    #[test]
    fn a_mouse_over_black_is_heard_now_and_then_and_a_click_always() {
        let (t, still) = (Instant::now(), POINT { x: 5, y: 5 });
        let at = |ms| t + Duration::from_millis(ms);
        let lock_screen = |here| Shows { lock: true, ask: "", stuck: false, here, no_hello: false };
        let clock = Shows { lock: false, ..lock_screen(false) };
        for (shows, move_, click) in [(clock, Event::End, Event::End), (lock_screen(false), Event::Key, Event::Key), (lock_screen(true), Event::Fine, Event::Key)] {
            let mut ear = Ear { began: t, from: still, told: None };
            assert_eq!(ear.hears(WM_LBUTTONDOWN, still, at(900), shows), None, "it has only just come up");
            assert_eq!(ear.hears(WM_MOUSEMOVE, still, at(2_000), shows), None, "nobody has touched it");
            let heard: Vec<u64> = (2_000..4_000).step_by(10).filter(|ms| ear.hears(WM_MOUSEMOVE, POINT { x: *ms as i32, y: 0 }, at(*ms), shows) == Some(move_)).collect();
            assert_eq!(heard, [2_000, 2_400, 2_800, 3_200, 3_600]);
            for ms in 3_990..4_000 { assert_eq!(ear.hears(WM_RBUTTONDOWN, still, at(ms), shows), Some(click)); }
            assert_eq!(ear.hears(WM_TIMER, still, at(5_000), shows), None);
        }
    }

    #[test]
    fn the_page_knows_whether_hello_can_help() {
        let shows = |no_hello| Shows { lock: true, ask: "locking", stuck: true, here: false, no_hello };
        assert!(has_hello(false, true, &shows(false)));
        assert!(!has_hello(false, false, &shows(false)), "this PC has none");
        assert!(!has_hello(false, true, &shows(true)), "it was wanted, and could not ask");
        assert!(has_hello(true, false, &shows(true)), "in a safe run nobody is asked");
        assert_eq!([Reply::Verified, Reply::Refused, Reply::GaveUp, Reply::Missing].map(|r| heard(3, r)), [Event::Verified(3), Event::Refused(3), Event::GaveUp(3), Event::Missing(3)]);
    }
}
