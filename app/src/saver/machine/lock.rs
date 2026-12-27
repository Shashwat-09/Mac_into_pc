//! The lock screen: the same window as the clock, but it never just ends.
//!
//! WHAT IT IS, honestly: a cover before an open session that turns into the lock of Windows whenever something is wrong. Not a lock
//! of its own. With `lock_here` off (as delivered) it does no more than look good until the first key, and then Windows locks. With
//! `lock_here` on the session stays open behind it, and only the "yes" of Windows Hello for the question that is open takes it away.
//! Who has the PC open with tools of his own is not stopped by this. Who needs that protection leaves `lock_here` off.
//!
//! THE RULE: once somebody asked for a lock, there are two ways to the desktop: Windows has locked, or Windows Hello said yes.
//! Everything else that happens (another program in front, UAC, Ctrl+Alt+Del, sleep, a session taken elsewhere, a page or a window
//! that is gone or silent, no hook for the keys, Mac_into_pc closing, a question refused three times or open for two minutes) makes us
//! ask Windows for its lock, and the cover stays until that is there. Windows is asked again and again. What it is asked while a
//! screen of its own is up it does not hear, so when that screen goes it is asked anew at once: Task Manager may come from there.
//! Only when it has refused for good it is asked at its slow pace then, and not while the question of Windows Hello is open: nobody
//! is locked out in the middle of his PIN.
//! When the cover does not stand within `LATE`, Windows locks without it. When Mac_into_pc itself dies, its helper process sees the
//! flag that `Do::Guard` set and locks (lockscreen.rs).
//!
//! NOBODY IS LEFT BEFORE IT EITHER: where a rule of Windows forbids locking, the cover is not opened at all (`never_locks` in
//! saver.rs). Should Windows refuse for good for another reason, a key opens the question of Windows Hello, whatever `lock_here`
//! says. Without Windows Hello only Ctrl+Alt+Del is left then, where Windows itself signs out and what was not saved is lost. The
//! cover stays even so, and the page says it (`has_no_hello`): nobody but the user may see his desktop.
//!
//! SOME PCS LOCK AND NEVER SAY SO. There the user is locked again after his sign-in, until Windows was asked `TRIES` times. When
//! screens of its own came meanwhile and stayed, they were its lock, and from then on the clock asks no more: the wish rests, and
//! the cover stays. Windows is asked again for another program in front or a hole in the cover, for as long as that is so; once for
//! sleep, a session elsewhere, Alt+F4 and the button for its sign-in; and once for a touch that Windows Hello did not answer with
//! yes, so that a PC that does say "locked" gets its lock. Only not for touches within `SPARED` after a screen of Windows: he who
//! has just signed in would be locked out by his own hand.
//! A PC that has said "locked" before (`says`, also in an earlier run: lockscreen.rs keeps it) is none of these. A screen that came
//! without that word was not its lock but Ctrl+Alt+Del, so there no wish rests: Windows is asked until it locks. Only when `DOUBTED`
//! wishes in the open and as many screens brought no such word it is believed no more: that PC has changed.
use super::*;

/// From the wish to the screen. The lock of Windows comes in its place after that.
pub const LATE: u64 = 4_000;
/// So long it may take to get the front.
pub const FOCUS: u64 = 3_000;
/// The page is asked so often whether it lives, and has so long to answer.
pub const PING: u64 = 2_000;
pub const PONG: u64 = 4_000;
/// Nobody tells us for so long whether the desktop is ours.
pub const SILENT: u64 = 10_000;
/// Nor whether Windows has locked: from here on that thread hangs, and is not just slow.
pub const MUTE: u64 = 1_000;
/// The question of Windows Hello: open at most so long, refused at most so often. Its window may need `LINGER` to go.
pub const ASKING: u64 = 120_000;
pub const FAILS: u8 = 3;
pub const LINGER: u64 = 2_000;
/// Windows is asked for its lock so often at the pace of `LOCK`. Then every `SLOWLY` while the cover stands; without one it is said.
pub const TRIES: u32 = 5;
pub const SLOWLY: u64 = 10_000;
/// A screen of Windows that stays so long may be its lock; Ctrl+Alt+Del and back is shorter. After so many of them the wish rests.
pub const STAYED: u64 = 2_000;
pub const STAYS: u32 = 3;
/// So many of them, each right after a wish, and a PC that used to say "locked" says it no more.
pub const DOUBTED: u32 = 12;
/// Who is back from such a screen may touch what he likes for so long.
pub const SPARED: u64 = 600_000;
/// The clock lifts and the wallpaper goes over into the desktop.
pub const LIFT: u64 = 1_200;
/// Keys that the page does not hear: Windows is asked after so long.
pub const UNHEARD: u64 = 10_000;
/// A film in the cover keeps the display on, so it plays only for so long after the last input.
pub const FILM_ENDS: u64 = 600_000;
/// Safe run: the key that ends it comes at least so long after the first.
pub const SECOND: u64 = 1_000;

/// Windows owes us a lock. `at`: when it was asked last. `asks`: how often, but only where it can hear it. `behind`: since when a
/// screen of its own is up. `mute`: since when it is, and nobody says whether that is the lock. `stays`: how many of them stayed,
/// `back`: when the last one went. `anew`: it is to be asked although the wish rests. `wish`: when it was asked last where it can hear it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Debt { at: u64, asks: u32, refused: bool, behind: Option<u64>, mute: Option<u64>, stays: u32, back: Option<u64>, anew: bool, wish: Option<u64> }

#[derive(Debug, Default)]
pub struct Lock {
    /// This screen is the lock screen. Else it is the screen saver, and nothing here matters.
    on: bool,
    guards: bool,
    debt: Option<Debt>,
    /// The question that is open: its number, and since when.
    open: Option<(u32, u64)>,
    questions: u32,
    fails: u8,
    refused: bool,
    /// Windows Hello is not there.
    missing: bool,
    /// The cover does not hold what is behind it. Only looked at while Windows owes us a lock.
    hole: bool,
    answered: Option<u64>,
    pinged: Option<u64>,
    next_ping: u64,
    silent: Option<u64>,
    /// Since when a monitor shows the desktop, nobody has the front, and keys are pressed that the page does not hear.
    gap: Option<u64>,
    nobody: Option<u64>,
    unheard: Option<u64>,
    /// When the front was wanted back last.
    fronted: Option<u64>,
    /// When a message said that Windows has locked.
    said: Option<u64>,
    /// The first key of a safe run.
    knock: Option<u64>,
    /// Windows says "locked" on this PC: it has done so before.
    says: bool,
    /// How many of its screens came right after a wish, stayed, and did not say it. Over all covers, until it says it again.
    doubts: u32,
}

impl Lock {
    fn begin(&mut self, now: u64) { *self = Lock { on: true, guards: self.guards, debt: self.debt, questions: self.questions, says: self.says, doubts: self.doubts, next_ping: now + PING, ..Lock::default() }; }
    fn stuck(&self) -> bool { self.debt.is_some_and(|d| d.asks > TRIES) }
    /// `silent`: Windows does not answer now, so a lock would not be heard on any PC.
    fn spares(&self, now: u64, silent: bool) -> bool { self.stuck() && (!self.says || silent) && self.debt.is_some_and(|d| d.stays >= STAYS && d.back.is_some_and(|at| now.saturating_sub(at) < SPARED)) }
    pub(super) fn owes(&self) -> bool { self.debt.is_some() }
    pub(super) fn is_on(&self) -> bool { self.on }
    pub(super) fn end(&mut self) { self.on = false; }
    /// The message that Windows has locked is only a reason to look, because any program can send it. It is true when Windows says
    /// the same, or when the input is on another desktop: some PCs never say "locked".
    pub(super) fn has_locked(&mut self, now: u64, seen: &Seen, event: Event) -> bool {
        if event == Event::Locked { self.said = Some(now); }
        let locked = seen.locked || (seen.behind() && self.said.is_some_and(|at| now.saturating_sub(at) < LOCK));
        if locked { (self.says, self.doubts) = (true, 0); }
        locked
    }
    pub(super) fn turn_back(&mut self, now: u64) {
        if let Some(d) = &mut self.debt {
            d.at = d.at.min(now);
            for at in [&mut d.mute, &mut d.behind, &mut d.back, &mut d.wish] { *at = at.map(|at| at.min(now)); }
        }
        if let Some((_, at)) = &mut self.open { *at = now.min(*at); }
        self.said = self.said.map(|at| at.min(now));
    }
}

impl Machine {
    /// `says`: an earlier run has heard Windows say "locked" on this PC.
    pub fn knowing(mut self, says: bool) -> Machine {
        self.lock.says = says;
        self
    }
    pub fn says_locked(&self) -> bool { self.lock.says }
    /// Lock screen or screen saver.
    pub fn is_lock(&self) -> bool { self.lock.on }
    /// For the page: "" | "asking" | "refused" | "locking".
    pub fn ask(&self) -> &'static str {
        match &self.lock {
            l if !l.on => "",
            l if l.open.is_some() => "asking",
            l if l.debt.is_some() => "locking",
            l if l.refused => "refused",
            _ => "",
        }
    }
    /// Windows does not lock, however often it is asked.
    pub fn is_stuck(&self) -> bool { self.lock.on && self.lock.stuck() }
    /// Windows Hello was wanted on this screen, and there is none.
    pub fn has_no_hello(&self) -> bool { self.lock.on && self.lock.missing }

    /// Somebody asked for a lock. Whatever we are at, it ends in one.
    pub(super) fn wanted(&mut self, now: u64, seen: &Seen, out: &mut Vec<Do>) {
        match &mut self.phase {
            Phase::Making { .. } if self.lock.on => return, // answered when it opens
            Phase::On { .. } if self.lock.on => return out.push(Do::Answer(true)),
            Phase::Off if !self.leaving && !seen.secure && self.lock.debt.is_none() => {
                self.make(now, true, out);
                return self.lock.begin(now);
            }
            // The clock is there, or on its way: it becomes the lock screen.
            Phase::Making { since, by_hand, .. } => {
                (*since, *by_hand) = (now, true);
                return self.lock.begin(now);
            }
            Phase::On { shown, mark, input, .. } => {
                (*shown, *mark, *input) = (now, now + TAIL, None);
                self.lock.begin(now);
                return out.push(Do::Answer(true));
            }
            _ => {}
        }
        if self.safe { return out.push(Do::Answer(false)); }
        self.demand(now, out);
        out.push(Do::Answer(true));
    }

    /// Windows shall lock. It is asked until it has. Never in a safe run.
    pub(super) fn demand(&mut self, now: u64, out: &mut Vec<Do>) {
        if self.safe { return; }
        if let Some(d) = &mut self.lock.debt { return d.anew = true; }
        if self.lock.open.take().is_some() {
            self.lock.answered = Some(now);
            out.push(Do::Unask);
        }
        self.lock.refused = false;
        let behind = self.seen.behind();
        let since = behind.then_some(now);
        self.lock.debt = Some(Debt { at: now, asks: u32::from(!behind), refused: false, behind: since, mute: None, stays: 0, back: None, anew: false, wish: (!behind).then_some(now) });
        out.push(Do::Lock);
    }

    /// The same for what comes with every touch when there is no Windows Hello, or it does not work.
    fn touched(&mut self, now: u64, out: &mut Vec<Do>) { if !self.lock.spares(now, self.seen.silent) { self.demand(now, out); } }

    pub(super) fn collect(&mut self, now: u64, seen: &Seen, event: Event, locked: bool, out: &mut Vec<Do>) {
        let (cover, away) = match self.phase { Phase::On { ours, away, .. } if self.lock.on => (Some(ours), away), _ => (None, None) };
        let (open, hole) = (self.lock.open.is_some(), self.lock.hole);
        let Some(d) = &mut self.lock.debt else { return };
        // Without a window of ours no message comes. When the thread that asks Windows hangs as well, another desktop is the lock:
        // who has signed in again must not be locked out by a wish of before. UAC is another desktop as well, so one slow look is not enough.
        if seen.silent && seen.behind() { d.mute.get_or_insert(now); } else { d.mute = None; }
        let hangs = d.mute.is_some_and(|at| now.saturating_sub(at) >= MUTE);
        if locked || (cover.is_none() && hangs && !d.refused) { return self.lock.debt = None; }
        d.refused |= event == Event::NotLocked;
        // Its own screen went without a lock, as far as we know: what was asked behind it was asked in vain. How often it was asked in
        // the open still counts, or a PC that never says "locked" would lock its user again after every sign-in.
        let (gone, stuck) = (d.behind.filter(|_| !seen.behind()), d.asks > TRIES);
        let anew = gone.is_some() && !stuck;
        if gone.is_some() { (d.at, d.back) = (if stuck { now } else { d.at }, Some(now)); }
        if gone.is_some_and(|at| now.saturating_sub(at) >= STAYED) { (d.stays, d.anew) = (d.stays.saturating_add(1), false); }
        // Ctrl+Alt+Del at some other moment says nothing about this PC.
        if gone.is_some_and(|at| now.saturating_sub(at) >= STAYED && d.wish.is_some_and(|w| at >= w && at - w < LOCK)) { self.lock.doubts += 1; }
        if self.lock.doubts >= DOUBTED { (self.lock.says, self.lock.doubts) = (false, 0); }
        d.behind = if seen.behind() { d.behind.or(Some(now)) } else { None };
        // A window of ours that is gone cannot have the front. That another one has it is no reason to hurry then, once Windows refuses.
        let other = cover.is_some_and(|ours| (seen.exists || !stuck) && seen.front != 0 && seen.front != ours && !seen.question);
        // The cover holds, nobody is before it, and nothing new came: then it is not the clock that asks.
        let calm = stuck && cover.is_some() && away.is_none_or(|at| now.saturating_sub(at) < AWAY) && !hole && !d.anew;
        if calm && open { return d.at = now; }
        if calm && d.stays >= STAYS && (!self.lock.says || seen.silent) { return; }
        let pace = if anew { 0 } else if other { RETRY } else if stuck { SLOWLY } else if d.refused { RETRY } else { LOCK };
        if now.saturating_sub(d.at) < pace { return; }
        // Without a cover the user sees his desktop, so he is told. Behind a screen of Windows he does not see it yet.
        if cover.is_none() && d.asks >= TRIES && !seen.secure {
            self.lock.debt = None;
            return out.extend([Do::Log("Windows did not lock the PC, however often it was asked"), Do::Unlocked]);
        }
        (d.at, d.refused) = (now, false);
        if d.behind.is_none() { (d.asks, d.anew, d.wish) = (d.asks.saturating_add(1), false, Some(now)); }
        out.push(Do::Lock);
    }

    /// The flag for the helper process and the hook for the keys: from the wish until Windows has locked or Hello said yes.
    pub(super) fn guards(&mut self, out: &mut Vec<Do>) {
        let up = self.lock.on && !self.safe && matches!(self.phase, Phase::Making { .. } | Phase::On { .. });
        let want = up || self.lock.debt.is_some();
        if want == self.lock.guards { return; }
        self.lock.guards = want;
        if want { out.insert(0, Do::Guard(true)); } else { out.push(Do::Guard(false)); }
    }

    /// Nothing covers the desktop yet, so this is short.
    pub(super) fn arriving(&mut self, now: u64, seen: &Seen, event: Event, slept: bool, locked: bool, out: &mut Vec<Do>) {
        let Phase::Making { since, made, alive, .. } = &mut self.phase else { return };
        match event {
            Event::Made(turn, h) if turn == self.turn => *made = Some((now, h)),
            Event::Alive => *alive = true,
            _ => {}
        }
        let (since, made, alive) = (*since, *made, *alive);
        if locked {
            out.push(Do::Answer(true));
            return self.leave(now, made.is_some(), out);
        }
        let failed = event == Event::Failed(self.turn) || (made.is_some() && !seen.exists);
        let wrong = slept || failed || seen.secure || self.leaving || now.saturating_sub(since) >= LATE;
        if wrong || matches!(event, Event::End | Event::Suspend | Event::Resume | Event::Lost) {
            out.push(Do::Log("the lock screen did not stand in time"));
            self.demand(now, out);
            out.push(Do::Answer(!self.safe));
            return self.leave(now, failed || made.is_some(), out);
        }
        let Some((_, ours)) = made.filter(|_| alive) else { return };
        self.phase = Phase::On { shown: now, mark: now + TAIL, ours, input: None, minutes: seen.minutes, before: seen.front, held: false, away: None };
        self.lock.next_ping = now + PING;
        out.extend([Do::Show, Do::Answer(true)]);
    }

    /// The cover stands. It leaves this phase only when Windows has locked, or for the answer to the question that is open.
    pub(super) fn guarded(&mut self, now: u64, seen: &Seen, event: Event, slept: bool, locked: bool, out: &mut Vec<Do>) {
        let Phase::On { shown, mark, ours, input, held, away, .. } = &mut self.phase else { return };
        let since = |at: u64| now.saturating_sub(at);
        let l = &mut self.lock;
        if locked {
            if l.open.take().is_some() { out.push(Do::Unask); }
            return self.close(now, out);
        }
        match event {
            Event::Alive => l.pinged = None,
            Event::Fine | Event::Key => (*input, l.unheard, *mark) = (None, None, now),
            _ => {}
        }
        if seen.input > *mark && input.is_none() { *input = Some(now); }
        // While the question is open the keys are for its window. One that went astray while it came up is done with, too.
        if l.open.is_some() { (l.unheard, *mark) = (None, seen.typed.max(*mark)); } else if seen.typed > *mark { l.unheard.get_or_insert(now); }
        *held |= seen.front == *ours;
        let (owed, asks) = (l.debt.is_some(), l.open.is_some() || l.answered.is_some_and(|at| since(at) < LINGER));
        // Nor need the page answer for what was typed or clicked at Windows itself, up to the moment its screen went.
        if owed && (asks || seen.behind() || l.debt.is_some_and(|d| d.back == Some(now))) { (*input, l.unheard, *mark) = (None, None, seen.input.max(seen.typed).max(*mark)); }
        let theirs = seen.question && asks;
        let other = seen.front != 0 && seen.front != *ours && !theirs && (*held || since(*shown) >= FOCUS);
        if other { away.get_or_insert(now); } else { *away = None; }
        let keep = |at: &mut Option<u64>, holds: bool| if holds { at.get_or_insert(now); } else { *at = None; };
        keep(&mut l.silent, seen.silent);
        keep(&mut l.gap, seen.gap);
        keep(&mut l.nobody, seen.front == 0 && since(*shown) >= FOCUS);

        let long = |at: Option<u64>, most: u64| at.is_some_and(|at| since(at) >= most);
        let untrue = long(l.said, LOCK);
        if untrue { l.said = None; }
        let (stuck, asked) = (l.stuck(), l.open.map(|(_, at)| at));
        let gone = !seen.exists || (!seen.visible && since(*shown) >= RETRY);
        l.hole = self.leaving || seen.bare || long(l.gap, RETRY) || (gone && !theirs);
        let once = slept || matches!(event, Event::Suspend | Event::Resume | Event::Lost | Event::End);
        // Once a lock is owed, a screen of Windows may be just that, and its silence says nothing new.
        let wrong = match event {
            _ if slept => "the PC slept",
            Event::Suspend | Event::Resume => "the PC slept",
            Event::Lost => "the session went elsewhere",
            Event::End => "its window was to be closed",
            _ if self.leaving => "Mac_into_pc closes",
            _ if seen.secure && !owed => "Windows shows a screen of its own",
            _ if gone => "its window is gone",
            _ if long(*away, AWAY) => "another program is in front",
            _ if !seen.here && long(*input, ANSWER) => "its page did not answer an input",
            _ if long(l.pinged, PONG) => "its page does not answer",
            _ if long(l.silent, SILENT) && !owed => "Windows does not answer",
            _ if long(l.unheard, UNHEARD) => "nobody hears the keys",
            _ if long(l.gap, RETRY) => "a monitor is not covered",
            _ if untrue => "Windows was said to have locked, and has not",
            _ if seen.plays_film && since(seen.input.max(*shown)) >= FILM_ENDS => "nobody came, and its film keeps the PC awake",
            _ if seen.bare => "nothing holds back the keys, or no helper is there",
            _ if long(asked, ASKING) => "nobody answered the question",
            _ if asked.is_some() && !seen.here && !stuck => "signing in here was switched off",
            _ => "",
        };
        if !wrong.is_empty() {
            if self.safe {
                out.push(Do::Log(wrong));
                return self.fade(now, out);
            }
            if !owed {
                out.extend([Do::Log("the lock screen asks Windows to lock:"), Do::Log(wrong)]);
            } else if long(asked, ASKING) {
                self.lock.open = None;
                out.push(Do::Unask);
            }
            if once || !owed { self.demand(now, out); } else if !self.lock.hole { self.touched(now, out); }
        }
        // What is typed goes to the window in front, so it must be ours. Never taken from the window of the question.
        let (l, pace) = (&mut self.lock, if other { RETRY } else { FOCUS });
        let lost = (other && l.owes()) || long(l.unheard, FOCUS) || long(l.nobody, RETRY);
        if lost && l.open.is_none() && l.fronted.is_none_or(|at| since(at) >= pace) {
            l.fronted = Some(now);
            out.push(Do::Front);
        }
        self.tried(now, seen, event, stuck, out);
        let l = &mut self.lock;
        if matches!(self.phase, Phase::On { .. }) && l.debt.is_none() && l.pinged.is_none() && now >= l.next_ping {
            (l.pinged, l.next_ping) = (Some(now), now + PING);
            out.push(Do::Ping);
        }
    }

    /// What the user does, and what Windows Hello says to it.
    fn tried(&mut self, now: u64, seen: &Seen, event: Event, stuck: bool, out: &mut Vec<Do>) {
        let l = &mut self.lock;
        let mine = |n: u32| l.open.is_some_and(|(open, _)| open == n) && (l.debt.is_none() || stuck);
        match event {
            Event::Key if self.safe => {
                if l.knock.is_some_and(|at| now.saturating_sub(at) >= SECOND) { return self.fade(now, out); }
                l.knock.get_or_insert(now);
                if seen.here && l.open.is_none() { l.open = Some((0, now)); } // for the page: nobody is asked
            }
            Event::SignIn if self.safe => self.fade(now, out),
            Event::Key if stuck || (seen.here && l.debt.is_none()) => {
                if l.open.is_some() { return; }
                l.questions = l.questions.wrapping_add(1);
                (l.open, l.refused) = (Some((l.questions, now)), false);
                out.push(Do::Ask(l.questions));
            }
            Event::Key | Event::SignIn => self.demand(now, out),
            Event::Verified(n) if mine(n) => {
                (l.open, l.debt) = (None, None);
                out.push(Do::Log("the lock screen was unlocked"));
                self.fade(now, out);
            }
            Event::Refused(n) if mine(n) => {
                (l.open, l.answered, l.refused, l.missing) = (None, Some(now), true, false);
                l.fails = l.fails.saturating_add(1);
                if l.fails >= FAILS { self.touched(now, out); } else { out.push(Do::Front); }
            }
            Event::Missing(n) | Event::GaveUp(n) if mine(n) => {
                (l.open, l.answered, l.missing) = (None, Some(now), event == Event::Missing(n));
                self.touched(now, out);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: u64 = 100_000_000;
    const OURS: isize = 7;
    const THEIRS: isize = 5;
    const HELLO: isize = 9;

    /// A PC with a page that lives and a Windows that locks when `obeys`. Nothing of the real ones is touched.
    struct Pc { now: u64, m: Machine, seen: Seen, obeys: bool, page: bool, covered: bool, out: Vec<Do> }
    impl Pc {
        fn new(here: bool, safe: bool) -> Pc {
            let seen = Seen { input: START, front: THEIRS, minutes: 10, here, ..Seen::default() };
            Pc { now: START, m: Machine::new(safe, START), seen, obeys: true, page: true, covered: false, out: Vec::new() }
        }
        /// The lock screen stands and has the front.
        fn on(here: bool) -> Pc { Pc::up(Pc::new(here, false)) }
        fn up(mut pc: Pc) -> Pc {
            let out = pc.step(Event::Lock);
            assert!(out.contains(&Do::Make(1)) && (pc.m.safe || out[0] == Do::Guard(true)), "{out:?}");
            pc.seen.exists = true;
            pc.now += 300;
            pc.step(Event::Made(1, OURS));
            assert_eq!(pc.step(Event::Alive), [Do::Show, Do::Answer(true)]);
            (pc.seen.visible, pc.seen.front, pc.covered) = (true, OURS, true);
            pc.pass(2_000);
            assert!(pc.stands());
            pc
        }
        /// The page answers, and Windows locks 300 ms after it was asked. The cover may go only for these two reasons.
        fn step(&mut self, e: Event) -> Vec<Do> {
            let yes = matches!(e, Event::Verified(_));
            let mut out = self.m.step(self.now, &self.seen, e);
            out.retain(|d| !matches!(d, Do::Hush(_) | Do::Warm));
            if out.contains(&Do::Ping) && self.page { out.extend(self.m.step(self.now, &self.seen, Event::Alive)); }
            if self.covered && out.iter().any(|d| matches!(d, Do::Fade | Do::Destroy | Do::Guard(false) | Do::Unlocked)) {
                assert!(self.seen.locked || e == Event::Locked || yes || self.m.safe, "open after {e:?}: {out:?}");
                self.covered = false;
            }
            for d in &out { if *d == Do::Destroy { (self.seen.exists, self.seen.visible) = (false, false); } }
            self.out.extend(&out);
            out
        }
        fn stands(&self) -> bool { self.covered && matches!(self.m.phase, Phase::On { .. }) }
        /// Lets time pass as the engine would.
        fn pass(&mut self, ms: u64) -> &mut Pc {
            let end = self.now + ms;
            while self.now < end {
                self.now = (self.now + self.m.wait(self.now)).min(end);
                self.step(Event::Look);
            }
            self
        }
        fn asked(&self) -> usize { self.out.iter().filter(|d| **d == Do::Lock).count() }
        /// Within `most` Windows is asked, the cover stays until it has locked, and is gone then.
        fn locks_within(mut self, most: u64, why: &str) {
            let end = self.now + most;
            while self.asked() == 0 && self.now < end { self.pass(50); }
            assert!(self.asked() == 1 && self.stands(), "{why}: not asked, or open");
            assert_eq!(self.m.ask(), "locking", "{why}");
            // Whatever the user or Hello do now, it stays.
            for e in [Event::Key, Event::SignIn, Event::End, Event::Verified(1), Event::Refused(1), Event::Fine, Event::NotLocked] {
                self.step(e);
                assert!(self.stands(), "{why}: {e:?}");
            }
            if !self.obeys { return; }
            self.now += 300;
            (self.seen.locked, self.seen.secure) = (true, true);
            let out = self.step(Event::Locked);
            assert!(out.contains(&Do::Fade) && out.contains(&Do::Destroy) && out.last() == Some(&Do::Guard(false)), "{why}: {out:?}");
            self.pass(500);
            assert!(self.m.is_off(), "{why}");
        }
        fn question(&self) -> u32 { self.out.iter().rev().find_map(|d| if let Do::Ask(n) = d { Some(*n) } else { None }).expect("no question") }
        fn asking() -> Pc {
            let mut pc = Pc::on(true);
            assert!(pc.step(Event::Key).contains(&Do::Ask(1)));
            assert_eq!(pc.m.ask(), "asking");
            (pc.seen.front, pc.seen.question) = (HELLO, true);
            pc.pass(1_000);
            assert!(pc.stands() && pc.asked() == 0, "its window in front is no other program");
            pc
        }
    }

    type Way = (&'static str, u64, fn(&mut Pc));
    /// What asks Windows for the lock, with both settings, and how long that may take.
    const WAYS: [Way; 19] = [
        ("the button for the sign-in of Windows", 0, |pc| { pc.step(Event::SignIn); }),
        ("page dead", PING + PONG + 500, |pc| pc.page = false),
        ("window gone", 300, |pc| (pc.seen.exists, pc.seen.visible) = (false, false)),
        ("window hidden", 300, |pc| pc.seen.visible = false),
        ("other program in front", AWAY + 600, |pc| (pc.seen.front, pc.seen.question) = (99, false)),
        ("the one before in front again", AWAY + 600, |pc| (pc.seen.front, pc.seen.question) = (THEIRS, false)),
        ("Ctrl+Alt+Del", 300, |pc| pc.seen.secure = true),
        ("Task Manager after Ctrl+Alt+Del", 100, |pc| { behind(pc, 11_000, false); pc.out.clear(); (pc.seen.secure, pc.seen.front, pc.seen.question) = (false, 99, false); }),
        ("a monitor without a cover", RETRY + 600, |pc| pc.seen.gap = true),
        ("UAC in a window", 300, |pc| (pc.seen.secure, pc.seen.prompt) = (true, true)),
        ("sleep", 0, |pc| { pc.step(Event::Suspend); }),
        ("resume", 0, |pc| { pc.step(Event::Resume); }),
        ("slept without a word", 0, |pc| { pc.now += SLEPT + 1; pc.step(Event::Look); }),
        ("the clock went back", 0, |pc| { pc.now -= 50_000; pc.step(Event::Look); }),
        ("session elsewhere", 0, |pc| { pc.step(Event::Lost); }),
        ("Alt+F4", 0, |pc| { pc.step(Event::End); }),
        ("hook or helper gone", 300, |pc| pc.seen.bare = true),
        ("Windows says nothing", SILENT + 500, |pc| pc.seen.silent = true),
        ("Mac_into_pc closes", 0, |pc| { pc.step(Event::Quit); }),
    ];

    #[test]
    fn every_way_out_ends_in_the_lock_of_windows() {
        for here in [false, true] {
            for (why, most, happens) in WAYS {
                if why == "Mac_into_pc closes" { continue; } // below: there it does not come back to Off
                let mut pc = Pc::on(here);
                happens(&mut pc);
                pc.locks_within(most, why);
            }
        }
        for (why, most, happens) in WAYS {
            if why == "Mac_into_pc closes" { continue; }
            let mut pc = Pc::asking();
            happens(&mut pc);
            pc.locks_within(most, &format!("{why}, with the question open"));
        }
    }

    #[test]
    fn without_lock_here_the_first_touch_locks() {
        let mut pc = Pc::on(false);
        pc.step(Event::Key);
        pc.locks_within(0, "key, click or movement");
        let mut pc = Pc::on(false); // the page saw nothing of it
        pc.seen.input = pc.now + 1;
        pc.now += 1;
        pc.locks_within(ANSWER + 500, "input without an answer");
        let mut pc = Pc::on(false); // the buttons of the player
        for _ in 0..20 {
            pc.now += 700;
            pc.seen.input = pc.now;
            pc.step(Event::Look);
            pc.now += 100;
            pc.step(Event::Fine);
        }
        assert!(pc.stands() && pc.asked() == 0);
    }

    #[test]
    fn it_stays_for_hours_while_nobody_comes() {
        for here in [false, true] {
            let mut pc = Pc::on(here);
            pc.pass(3 * 3_600_000);
            assert!(pc.stands() && pc.asked() == 0);
            assert!(pc.out.iter().filter(|d| **d == Do::Ping).count() > 1_000);
        }
    }

    #[test]
    fn hello_opens_it_and_nothing_else_does() {
        let mut pc = Pc::asking();
        for wrong in [Event::Verified(0), Event::Verified(2), Event::Refused(7), Event::Key, Event::Alive, Event::NotLocked] {
            pc.step(wrong);
            assert!(pc.stands() && pc.asked() == 0, "{wrong:?}");
        }
        let n = pc.question();
        let out = pc.step(Event::Verified(n));
        assert!(out.contains(&Do::Fade) && out.last() == Some(&Do::Guard(false)) && !out.contains(&Do::Destroy), "the page still lifts its clock: {out:?}");
        (pc.seen.front, pc.seen.question) = (OURS, false);
        let at = pc.now;
        while pc.seen.exists && pc.now < at + 5_000 { pc.pass(10); }
        assert!((LIFT..LIFT + 50).contains(&(pc.now - at)), "{}", pc.now - at);
        pc.pass(500);
        assert!(pc.m.is_off() && pc.asked() == 0);
        // An answer to a question that is over opens nothing.
        let mut pc = Pc::on(true);
        pc.step(Event::Verified(1));
        assert!(pc.stands(), "nobody asked");
        let mut pc = Pc::asking();
        pc.step(Event::Refused(1));
        pc.step(Event::Verified(1));
        assert!(pc.stands(), "too late");
        // Verified in the very moment in which something is wrong.
        let mut pc = Pc::asking();
        pc.seen.secure = true;
        pc.step(Event::Verified(1));
        pc.locks_within(0, "verified and UAC at once");
    }

    #[test]
    fn three_refusals_or_two_minutes() {
        let mut pc = Pc::asking();
        for n in 1..=2 {
            assert!(pc.step(Event::Refused(n)).contains(&Do::Front));
            assert_eq!(pc.m.ask(), "refused");
            pc.pass(LINGER - 100); // its window goes slowly
            (pc.seen.front, pc.seen.question) = (OURS, false);
            pc.pass(5_000);
            assert!(pc.stands() && pc.asked() == 0);
            assert!(pc.step(Event::Key).contains(&Do::Ask(n + 1)));
        }
        pc.step(Event::Refused(3));
        pc.locks_within(0, "refused three times");
        let mut pc = Pc::asking();
        pc.pass(ASKING - 2_000);
        assert!(pc.stands() && pc.asked() == 0);
        pc.pass(1_500);
        assert!(pc.out.contains(&Do::Unask), "the question goes too");
        pc.locks_within(0, "open for two minutes");
        let mut pc = Pc::asking();
        pc.step(Event::Missing(1));
        pc.locks_within(0, "no Hello on this PC");
        let mut pc = Pc::asking(); // its window stays after the answer
        pc.step(Event::Refused(1));
        pc.locks_within(LINGER + AWAY + 600, "something of Windows stays in front");
    }

    #[test]
    fn settings_that_change_while_it_is_up() {
        let mut pc = Pc::asking();
        pc.seen.here = false;
        pc.locks_within(300, "lock_here off with the question open");
        let mut pc = Pc::on(true);
        pc.seen.here = false;
        pc.pass(10_000);
        assert!(pc.stands() && pc.asked() == 0);
        pc.step(Event::Key);
        pc.locks_within(0, "then a key locks");
        let mut pc = Pc::on(false);
        (pc.seen.here, pc.seen.minutes, pc.seen.locks) = (true, 0, true);
        pc.pass(10_000);
        assert!(pc.stands());
        assert!(pc.step(Event::Key).contains(&Do::Ask(1)), "on: it asks");
        assert!(pc.stands());
    }

    #[test]
    fn a_screen_that_does_not_come_is_replaced_by_the_lock_of_windows() {
        type Late = (&'static str, fn(&mut Pc));
        let ways: [Late; 8] = [
            ("no window", |_| {}),
            ("page late", |pc| { pc.seen.exists = true; pc.step(Event::Made(1, OURS)); }),
            ("failed", |pc| { pc.step(Event::Failed(1)); }),
            ("UAC", |pc| pc.seen.secure = true),
            ("sleep", |pc| { pc.step(Event::Suspend); }),
            ("Alt+F4", |pc| { pc.step(Event::End); }),
            ("Mac_into_pc closes", |pc| { pc.step(Event::Quit); }),
            ("the clock again", |pc| { pc.step(Event::ByHand); }),
        ];
        for (why, happens) in ways {
            let mut pc = Pc::new(true, false);
            pc.step(Event::Lock);
            happens(&mut pc);
            pc.pass(LATE);
            assert!(pc.asked() >= 1, "{why}");
            assert!(!pc.out.contains(&Do::Show), "{why}");
            // "false" when Mac_into_pc closes: then `lock_pc` asks Windows as well.
            assert_eq!(pc.out.iter().filter(|d| **d == Do::Answer(why != "Mac_into_pc closes")).count(), 1, "{why}: {:?}", pc.out);
            pc.pass(300);
            assert!(!pc.out.contains(&Do::Guard(false)), "{why}: the helper watches until Windows has locked");
        }
        // It comes when Windows has long been asked: never seen.
        let mut pc = Pc::new(true, false);
        pc.step(Event::Lock);
        pc.pass(LATE);
        assert!(pc.step(Event::Made(1, OURS)).contains(&Do::Destroy));
        // Windows refuses without a cover: said, not for ever tried.
        pc.pass(60_000);
        assert_eq!((pc.asked(), pc.out.iter().filter(|d| **d == Do::Unlocked).count()), (TRIES as usize, 1));
        assert_eq!(pc.out.last(), Some(&Do::Guard(false)));
        assert!(pc.m.is_off());
    }

    #[test]
    fn asked_for_in_every_phase() {
        // The clock is on, or goes, or waits for the lock.
        for (before, after) in [(vec![], 0), (vec![Event::End], 0), (vec![Event::End], FADE - 10), (vec![Event::End], FADE + 500)] {
            let mut pc = Pc::new(false, false);
            pc.step(Event::ByHand);
            pc.seen.exists = true;
            pc.step(Event::Made(1, OURS));
            pc.step(Event::Alive);
            (pc.seen.visible, pc.seen.front) = (true, OURS);
            pc.pass(3_000);
            for e in &before { pc.step(*e); }
            pc.pass(after);
            let out = pc.step(Event::Lock);
            assert_eq!(out[0], Do::Guard(true), "{out:?}");
            if before.is_empty() {
                pc.covered = true;
                assert!(pc.m.is_lock() && pc.stands());
                pc.step(Event::Key);
                pc.locks_within(0, "it became the lock screen");
            } else if after > FADE {
                assert_eq!(out[1], Do::Make(2), "all gone: a new one");
            } else {
                assert!(out.contains(&Do::Lock) && out.contains(&Do::Answer(true)), "no time to wait for its end: {out:?}");
            }
        }
        // Twice at once.
        let mut pc = Pc::new(false, false);
        pc.step(Event::Lock);
        assert_eq!(pc.step(Event::Lock), []);
        let mut pc = Pc::on(false);
        assert_eq!(pc.step(Event::Lock), [Do::Answer(true)]);
        // Before the clock was ready.
        let mut pc = Pc::new(false, false);
        pc.step(Event::ByHand);
        pc.step(Event::Lock);
        pc.seen.exists = true;
        pc.step(Event::Made(1, OURS));
        assert_eq!(pc.step(Event::Alive), [Do::Show, Do::Answer(true)]);
        assert!(pc.m.is_lock());
        // After it the next clock is a clock again.
        let mut pc = Pc::asking();
        pc.step(Event::Verified(1));
        pc.pass(2_000);
        assert_eq!(pc.step(Event::ByHand), [Do::Make(2)]);
        assert!(!pc.m.is_lock());
    }

    #[test]
    fn mac_into_pc_closes_and_the_flag_stays_until_windows_has_locked() {
        for here in [false, true] {
            let mut pc = Pc::on(here);
            assert!(pc.step(Event::Quit).contains(&Do::Lock));
            pc.pass(6_000);
            assert!(pc.stands() && !pc.m.is_closed(), "the process ends over it, and its helper locks");
            assert!(!pc.out.contains(&Do::Guard(false)));
            pc.seen.locked = true;
            pc.pass(300);
            assert!(pc.m.is_closed() && pc.out.contains(&Do::Guard(false)));
        }
    }

    #[test]
    fn windows_refuses_for_good_and_nobody_is_left_before_it() {
        let mut pc = Pc::on(false);
        pc.obeys = false;
        pc.step(Event::Key);
        for _ in 0..100 { pc.pass(300).step(Event::NotLocked); }
        assert!(pc.stands() && pc.m.is_stuck());
        let asked = pc.asked();
        assert!((TRIES as usize..20).contains(&asked), "{asked}");
        assert!(pc.step(Event::Key).contains(&Do::Ask(1)), "Hello may open it, even without lock_here");
        pc.step(Event::Refused(1));
        assert!(pc.stands());
        pc.step(Event::Key);
        let out = pc.step(Event::Verified(2));
        assert!(out.contains(&Do::Fade) && out.contains(&Do::Guard(false)));
        // Without Hello it stands, and Windows is asked on and on.
        let mut pc = Pc::on(false);
        pc.step(Event::Key);
        pc.pass(600_000);
        pc.step(Event::Key);
        pc.step(Event::Missing(1));
        assert!(pc.stands());
        assert!((60..75).contains(&pc.asked()), "{}", pc.asked());
    }

    #[test]
    fn it_must_get_the_front() {
        let mut pc = Pc::new(true, false);
        pc.step(Event::Lock);
        pc.seen.exists = true;
        pc.step(Event::Made(1, OURS));
        pc.step(Event::Alive);
        (pc.seen.visible, pc.covered) = (true, true); // THEIRS keeps it: what is typed would land there
        pc.pass(FOCUS - 300);
        assert_eq!(pc.asked(), 0, "a moment is normal");
        pc.locks_within(1_000, "never got the front");
    }

    #[test]
    fn a_safe_run_never_locks_and_the_second_key_ends_it() {
        for here in [false, true] {
            let mut pc = Pc::up(Pc::new(here, true));
            pc.step(Event::Key);
            assert_eq!(pc.m.ask(), if here { "asking" } else { "" });
            pc.now += SECOND - 1;
            pc.step(Event::Key);
            assert!(pc.stands());
            pc.now += 1;
            assert!(pc.step(Event::Key).contains(&Do::Fade));
            pc.pass(3_000);
            assert!(pc.m.is_off());
            for (why, most, happens) in WAYS {
                let mut pc = Pc::up(Pc::new(here, true));
                happens(&mut pc);
                pc.pass(most + 3_000);
                assert!(!pc.stands(), "{why}");
                let bad = pc.out.iter().find(|d| matches!(d, Do::Lock | Do::Ask(_) | Do::Guard(_) | Do::Unlocked));
                assert_eq!(bad, None, "{why}");
            }
            let mut pc = Pc::new(here, true);
            pc.step(Event::Lock);
            pc.pass(LATE + 500);
            assert!(pc.out.contains(&Do::Answer(false)) && pc.asked() == 0);
        }
    }

    /// Made-up evenings: windows late or never, dead pages, clocks jumping, screens of Windows, right and wrong answers, a Windows
    /// that locks late, refuses or says nothing. From the moment the cover stands the desktop shows only after a lock or a yes, and
    /// what is wrong ends in a lock.
    #[test]
    fn whatever_happens_the_desktop_stays_covered() {
        let (mut stood, mut locked, mut opened, mut stuck) = (0u32, 0u32, 0u32, 0u32);
        for seed in 1..=30_000u64 {
            let mut r = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
            let mut dice = move |n: u64| {
                r ^= r << 13;
                r ^= r >> 7;
                r ^= r << 17;
                (r >> 11) % n
            };
            let (mut now, obeys) = (START, dice(8) != 0);
            let mut m = Machine::new(false, now);
            let mut seen = Seen { input: now, front: THEIRS, minutes: dice(3) as u32, locks: dice(2) == 0, here: dice(3) != 0, ..Seen::default() };
            let mut page = dice(12) != 0;
            let mut coming: Vec<(u64, Event)> = Vec::new();
            let (mut covered, mut wished, mut question, mut guarded) = (false, None::<u64>, None::<u32>, false);
            for _ in 0..400 {
                let mut event = Event::Look;
                match dice(26) {
                    0 | 1 => { seen.input = now; event = if covered && page { Event::Key } else { Event::Look }; }
                    2 => event = Event::Lock,
                    3 => event = [Event::NotLocked, Event::Suspend, Event::Resume, Event::End, Event::Lost, Event::SignIn, Event::Fine, Event::ByHand][dice(8) as usize],
                    4 => (seen.secure, seen.prompt) = (dice(3) == 0, dice(6) == 0),
                    5 => (seen.front, seen.question) = [(OURS, false), (OURS, false), (HELLO, true), (99, false)][dice(4) as usize],
                    6 => seen.silent = dice(4) == 0,
                    7 => seen.here = dice(3) != 0,
                    8 if dice(6) == 0 => { let jump = dice(400_000); if dice(3) == 0 { now -= jump } else { now += jump } seen.input = seen.input.min(now); wished = wished.map(|_| now); }
                    9 => seen.bare = dice(8) == 0,
                    10 if dice(5) == 0 => page = !page,
                    11 => event = [Event::Verified(dice(6) as u32), Event::Refused(dice(6) as u32), Event::Missing(dice(6) as u32)][dice(3) as usize],
                    12 if seen.exists && dice(10) == 0 => (seen.exists, seen.visible) = (false, false),
                    _ => now += if dice(3) == 0 { dice(m.wait(now).min(5_000)) } else { m.wait(now).min(5_000) },
                }
                if event == Event::Look {
                    let next = (0..coming.len()).filter(|i| coming[*i].0 <= now).min_by_key(|i| coming[*i].0);
                    if let Some(i) = next { event = coming.remove(i).1; }
                }
                if event == Event::Locked { (seen.locked, seen.secure) = (true, true); locked += 1; }
                let was_locked = seen.locked;
                if let Event::Made(_, _) = event { seen.exists = true; }
                let yes = matches!((event, question), (Event::Verified(n), Some(q)) if n == q);
                if event == Event::Lock && !was_locked && !covered { wished.get_or_insert(now); }
                for d in m.step(now, &seen, event) {
                    match d {
                        Do::Make(turn) => {
                            let made = now + dice(1_500);
                            if dice(15) != 0 { coming.push((made, if dice(15) == 0 { Event::Failed(turn) } else { Event::Made(turn, OURS) })); }
                            if page { coming.push((made + dice(1_500), Event::Alive)); }
                        }
                        Do::Show => {
                            assert!(!m.is_lock() || (seen.exists && !seen.locked && !seen.secure), "seed {seed}");
                            (seen.visible, covered) = (true, m.is_lock());
                            stood += u32::from(covered);
                            if dice(8) != 0 { (seen.front, seen.question) = (OURS, false); }
                        }
                        Do::Ping => if page { coming.push((now + dice(200), Event::Alive)); },
                        Do::Lock if { wished = wished.map(|_| now); false } => {}
                        Do::Lock => if obeys && dice(4) != 0 { coming.push((now + dice(1_500), Event::Locked)); } else if dice(2) == 0 { coming.push((now + 50, Event::NotLocked)); },
                        Do::Ask(n) => {
                            assert!(covered, "seed {seed}");
                            question = Some(n);
                            coming.push((now + dice(20_000), [Event::Verified(n), Event::Refused(n), Event::Refused(n), Event::Missing(n)][dice(4) as usize]));
                        }
                        Do::Unask => question = None,
                        Do::Fade | Do::Destroy => {
                            if covered {
                                assert!(was_locked || yes, "seed {seed}: open after {event:?}");
                                opened += u32::from(yes);
                                (covered, wished) = (false, None);
                            }
                            if d == Do::Destroy { (seen.exists, seen.visible) = (false, false); }
                        }
                        Do::Guard(on) => {
                            assert!(on || !covered, "seed {seed}: the flag went before the cover");
                            guarded = on;
                        }
                        Do::Unlocked => { assert!(!covered && !was_locked, "seed {seed}"); wished = None; }
                        Do::Abandon => panic!("seed {seed}"),
                        _ => {}
                    }
                }
                if matches!(event, Event::Refused(_) | Event::Missing(_) | Event::Verified(_)) && question.is_some_and(|q| matches!(event, Event::Refused(n) | Event::Missing(n) | Event::Verified(n) if n == q)) { question = None; }
                assert!(!covered || guarded, "seed {seed}: covered and nobody watches");
                if covered { wished = None; }
                stuck += u32::from(m.is_stuck());
                // Asked for, and neither covered nor locked nor said that Windows refuses: then Windows was asked just now.
                if was_locked || !guarded { wished = None; }
                assert!(wished.is_none_or(|at| now < at + SLOWLY + 6_000), "seed {seed}: forgotten");
                if was_locked && !m.lock.owes() && dice(6) == 0 { (seen.locked, seen.secure) = (false, false); } // the user is back
            }
            // Now something is wrong for good, and Windows listens: locked soon.
            if covered && !seen.locked {
                seen.secure = false;
                seen.bare = true;
                let end = now + SLOWLY + LOCK + 1_000;
                let mut asked = m.lock.owes();
                while now < end && !asked { now += m.wait(now); asked = m.step(now, &seen, Event::Look).contains(&Do::Lock); }
                assert!(asked, "seed {seed}: wrong, and Windows is not asked");
                seen.locked = true;
                let out = m.step(now, &seen, Event::Locked);
                assert!(out.contains(&Do::Destroy) && out.contains(&Do::Guard(false)), "seed {seed}: {out:?}");
            }
        }
        assert!(stood > 10_000 && locked > 5_000 && opened > 300 && stuck > 300, "the test must really test: {stood} {locked} {opened} {stuck}");
    }

    // ---------- found by the reviewers of 24 Dec ----------
    /// Windows takes no wish for a lock while a screen of its own is up. `says`: it says so, else it is silent.
    fn behind(pc: &mut Pc, stay: u64, says: bool) {
        (pc.seen.secure, pc.seen.prompt) = (true, false);
        let end = pc.now + stay;
        while pc.now < end {
            let asked = pc.asked();
            pc.pass(100);
            if says && pc.asked() > asked { pc.step(Event::NotLocked); }
        }
    }

    #[test]
    fn a_task_manager_from_ctrl_alt_del_meets_a_new_wish_at_once() {
        for (here, says) in [(false, false), (false, true), (true, false), (true, true)] {
            for stay in (100..40_000).step_by(700) {
                let mut pc = Pc::on(here);
                behind(&mut pc, stay, says);
                assert!(!pc.m.is_stuck(), "{stay}: what is asked behind that screen says nothing about Windows");
                (pc.seen.secure, pc.seen.front) = (false, 99);
                pc.out.clear();
                pc.pass(100);
                assert!(pc.asked() == 1 && pc.out.contains(&Do::Front), "{stay}: {:?}", pc.out);
                // It stays, and Windows refuses: never longer than a second between two wishes, and the front is wanted back.
                for _ in 0..60 {
                    pc.step(Event::NotLocked);
                    pc.out.clear();
                    pc.pass(1_100);
                    assert!(pc.asked() >= 1 && pc.out.contains(&Do::Front) && pc.stands(), "{stay}: {:?}", pc.out);
                }
                assert!(pc.m.is_stuck(), "refused in the open: Hello may help");
                // Ctrl+Alt+Del and back while Hello asks: its yes still counts, and so does its no.
                pc.seen.front = OURS;
                pc.step(Event::Key);
                let n = pc.question();
                behind(&mut pc, 1_000, says);
                pc.seen.secure = false;
                pc.pass(500);
                if stay % 200 == 0 { pc.step(Event::Refused(n)); assert!(pc.stands() && pc.m.ask() == "locking"); } else { assert!(pc.step(Event::Verified(n)).contains(&Do::Fade)); }
            }
        }
    }

    /// Any evening with a Windows that never locks: whenever another program has been in front for a second, it was asked within that
    /// second, and it was asked at once when a screen of Windows went.
    #[test]
    fn nobody_keeps_the_front_for_long() {
        let mut met = 0u32;
        for seed in 1..=3_000u64 {
            let mut r = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
            let mut dice = move |n: u64| { r ^= r << 13; r ^= r >> 7; r ^= r << 17; (r >> 11) % n };
            let mut pc = Pc::on(dice(2) == 0);
            let (mut since, mut last) = (None::<u64>, 0);
            for _ in 0..300 {
                match dice(12) {
                    0 => (pc.seen.secure, pc.seen.prompt) = (dice(2) == 0, dice(5) == 0),
                    1 => pc.seen.front = [OURS, 99, 99, THEIRS][dice(4) as usize],
                    2 => { pc.step([Event::NotLocked, Event::Key, Event::Fine, Event::Lost][dice(4) as usize]); }
                    3 => pc.seen.silent = dice(3) == 0,
                    _ => {}
                }
                pc.out.clear();
                pc.pass(dice(400) + 1);
                if pc.asked() > 0 { last = pc.now; }
                let other = pc.seen.front != OURS && !pc.seen.secure;
                if other { since.get_or_insert(pc.now); } else { since = None; }
                if since.is_some_and(|at| pc.now - at > RETRY + 900) {
                    met += 1;
                    assert!(pc.now - last <= RETRY + 500, "seed {seed}: {} ms without a wish", pc.now - last);
                }
                assert!(pc.stands());
            }
        }
        assert!(met > 1_000, "{met}");
    }

    #[test]
    fn the_word_locked_alone_opens_nothing() {
        for here in [false, true] {
            // Any program can send that message.
            let mut pc = Pc::on(here);
            assert_eq!(pc.step(Event::Locked), []);
            assert!(pc.stands() && pc.asked() == 0);
            pc.locks_within(LOCK + 300, "Windows did not lock after all");
            // The message is a moment ahead of what Windows says itself.
            let mut pc = Pc::on(here);
            pc.step(Event::Locked);
            pc.pass(500);
            assert!(pc.stands() && pc.asked() == 0);
            pc.seen.locked = true;
            assert!(pc.step(Event::Look).contains(&Do::Destroy));
            // A PC that never says "locked": then its own desktop has the input. Also when the thread that asks hangs.
            for silent in [false, true] {
                let mut pc = Pc::on(here);
                (pc.seen.secure, pc.seen.silent) = (true, silent);
                assert!(pc.step(Event::Locked).contains(&Do::Destroy), "silent {silent}");
                pc.pass(500);
                assert!(pc.m.is_off() && pc.asked() == 0);
            }
            // UAC in a window is no other desktop.
            let mut pc = Pc::on(here);
            (pc.seen.secure, pc.seen.prompt) = (true, true);
            pc.step(Event::Locked);
            pc.locks_within(300, "UAC in a window and the message");
        }
        // With a lock owed and no cover it forgives nothing either.
        let mut pc = Pc::new(false, false);
        pc.step(Event::Lock);
        pc.step(Event::Failed(1));
        pc.step(Event::Locked);
        pc.pass(LOCK + 200);
        assert_eq!(pc.asked(), 2);
    }

    /// Switched off or in a safe run the engine sleeps for an hour. That is no sleep of the PC.
    #[test]
    fn the_first_wish_after_a_long_rest_opens_it() {
        for (minutes, safe) in [(10, false), (0, false), (10, true), (0, true)] {
            for rest in [SLEPT + 1, 600_000, NEVER] {
                let mut pc = Pc::new(false, safe);
                pc.seen.minutes = minutes;
                pc.step(Event::Look);
                pc.now += rest;
                pc.seen.input = pc.now;
                let out = pc.step(Event::Lock);
                assert_eq!(out.last(), Some(&Do::Make(1)), "minutes {minutes}, safe {safe}, {rest}: {out:?}");
                assert!(pc.m.is_lock() && !out.contains(&Do::Lock));
            }
        }
        // Asleep on the way to the screen is another thing.
        let mut pc = Pc::new(false, false);
        pc.step(Event::Lock);
        pc.now += SLEPT + 1;
        assert!(pc.step(Event::Look).contains(&Do::Lock));
    }

    #[test]
    fn a_monitor_without_a_cover_locks() {
        for here in [false, true] {
            let mut pc = Pc::on(here);
            pc.seen.gap = true;
            pc.pass(RETRY - 300);
            assert_eq!(pc.asked(), 0, "a moment: a new window is on its way");
            pc.seen.gap = false;
            pc.pass(5_000);
            assert_eq!(pc.asked(), 0);
            pc.seen.gap = true;
            pc.locks_within(RETRY + 600, "a monitor shows the desktop");
        }
    }

    /// A film keeps the display on, and the PC awake: not all night.
    #[test]
    fn a_film_does_not_play_all_night() {
        for here in [false, true] {
            let mut pc = Pc::on(here);
            pc.seen.plays_film = true;
            pc.pass(FILM_ENDS - 5_000);
            assert!(pc.stands() && pc.asked() == 0);
            pc.seen.input = pc.now; // somebody is there
            pc.step(Event::Fine);
            pc.pass(FILM_ENDS - 500);
            assert!(pc.stands() && pc.asked() == 0);
            pc.locks_within(1_000, "nobody came");
        }
    }

    /// The page came too late and the thread that asks Windows hangs. Windows locks `slow` after the first wish, and the user is back
    /// `back` later: from then on nobody may lock him out again.
    #[test]
    fn who_signed_in_is_not_locked_again() {
        for silent in [false, true] {
            for slow in [100, 900, 1_900, 2_500, 5_000] {
                for back in [1_500, 4_000, 20_000] {
                    let mut pc = Pc::new(false, false);
                    pc.step(Event::Lock);
                    pc.step(Event::Failed(1));
                    pc.seen.silent = silent;
                    pc.pass(slow);
                    (pc.seen.secure, pc.seen.locked) = (true, !silent);
                    pc.pass(back);
                    (pc.seen.secure, pc.seen.locked) = (false, false);
                    pc.out.clear();
                    pc.pass(60_000);
                    assert_eq!((pc.asked(), pc.out.contains(&Do::Unlocked)), (0, false), "silent {silent}, {slow}, {back}");
                }
            }
        }
    }

    #[test]
    fn keys_that_nobody_hears() {
        // The page answers every ping, but the keys go nowhere, or into a window of ours that hears nothing.
        for front in [0, OURS] {
            let mut pc = Pc::on(true);
            pc.seen.front = front;
            let at = pc.now + 1;
            while pc.asked() == 0 && pc.now < at + 20_000 {
                (pc.seen.typed, pc.seen.input) = (pc.now, pc.now);
                pc.pass(500);
            }
            assert!(pc.out.contains(&Do::Front), "first the front is taken back");
            assert!((UNHEARD..UNHEARD + 1_000).contains(&(pc.now - at)), "{front}: {}", pc.now - at);
            pc.locks_within(0, "nobody hears the keys");
        }
        // A page that answers hears them. Nor is a hand on the mouse or the volume anything to lock for.
        let mut pc = Pc::on(true);
        for _ in 0..100 {
            (pc.seen.typed, pc.seen.input) = (pc.now, pc.now);
            pc.pass(100);
            pc.step(Event::Fine);
            pc.seen.input = pc.now;
            pc.pass(700);
        }
        assert!(pc.stands() && pc.asked() == 0 && !pc.out.contains(&Do::Front), "{:?}", pc.out);
        // Nobody has the front, and nobody types: only taken back, now and then.
        let mut pc = Pc::on(true);
        pc.seen.front = 0;
        pc.pass(60_000);
        let fronts = pc.out.iter().filter(|d| **d == Do::Front).count();
        assert!(pc.asked() == 0 && (5..=25).contains(&fronts), "{fronts}");
        // While the question is open its window has the keys, and nobody takes the front from it.
        let mut pc = Pc::asking();
        pc.out.clear();
        for front in [HELLO, 0] {
            (pc.seen.front, pc.seen.question, pc.seen.typed) = (front, front == HELLO, pc.now);
            pc.pass(30_000);
        }
        assert!(pc.stands() && pc.asked() == 0 && !pc.out.contains(&Do::Front));
    }

    // ---------- found by the second reviewer of 24 Dec ----------
    fn told(pc: &Pc) -> bool { pc.out.contains(&Do::Unlocked) }
    /// The screen is on its way, its window is there, and UAC or Ctrl+Alt+Del comes up before the cover stands.
    fn overtaken() -> Pc {
        let mut pc = Pc::new(false, false);
        pc.step(Event::Lock);
        pc.seen.exists = true;
        pc.now += 300;
        pc.step(Event::Made(1, OURS));
        pc.seen.secure = true;
        pc.now += 100;
        pc.step(Event::Look);
        assert!(pc.out.contains(&Do::Answer(true)) && pc.asked() == 1, "whoever asked was told that it locks");
        pc
    }

    /// Windows needs more than 50 ms for one look now and then. That is no thread that hangs.
    #[test]
    fn a_slow_look_behind_a_screen_of_windows_forgives_no_wish() {
        for slow in [0, 1, 5, 9] {
            for early in [false, true] {
                let mut pc = if early { overtaken() } else { Pc::new(false, false) };
                if !early { // the wish itself comes while UAC is up
                    pc.seen.secure = true;
                    pc.step(Event::Look);
                    pc.step(Event::Lock);
                }
                for _ in 0..4 { // again and again, but never for a second without a break
                    pc.seen.silent = true;
                    for _ in 0..slow { pc.now += 100; pc.step(Event::Look); }
                    pc.seen.silent = false;
                    pc.pass(300);
                }
                pc.pass(20_000);
                assert!(pc.m.owes(), "{slow}: forgotten");
                pc.seen.secure = false; // "No": the desktop
                pc.out.clear();
                pc.pass(200);
                assert_eq!(pc.asked(), 1, "{slow}: asked anew at once");
                pc.pass(60_000);
                assert!(pc.asked() == TRIES as usize && told(&pc), "{slow}: Windows refuses, and that is said: {:?}", pc.out);
            }
        }
    }

    /// Windows said no once, and locks after its own screen went. The thread that asks it hangs: the no of before counts no more.
    #[test]
    fn a_refusal_counts_only_until_a_screen_of_windows_was_there() {
        let mut pc = Pc::new(false, false);
        pc.step(Event::Lock);
        pc.step(Event::Failed(1));
        pc.step(Event::NotLocked);
        for secure in [true, false, true] { pc.seen.secure = secure; pc.pass(300); }
        assert!(pc.m.owes());
        pc.seen.silent = true;
        pc.pass(MUTE + 200);
        assert!(!pc.m.owes(), "who signs in now stays signed in");
    }

    /// Made-up starts with UAC in between and one look of twenty that is slow: no wish ends without a lock and without a word.
    #[test]
    fn no_wish_is_lost_on_the_way_to_the_screen() {
        for seed in 1..=5_000u64 {
            let mut r = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
            let mut dice = move |n: u64| { r ^= r << 13; r ^= r >> 7; r ^= r << 17; (r >> 11) % n };
            let mut pc = Pc::new(dice(2) == 0, false);
            pc.step(Event::Lock);
            let (uac, made, began) = (dice(1_200), dice(900), pc.now);
            let mut there = false;
            while pc.now < began + 15_000 {
                let at = pc.now - began;
                if !there && at >= made { there = true; pc.seen.exists = !pc.m.is_off(); pc.step(Event::Made(1, OURS)); }
                pc.seen.secure = at >= uac && at < 10_000;
                pc.seen.silent = dice(20) == 0;
                pc.now += 100;
                pc.step(Event::Look);
            }
            pc.seen.silent = false;
            pc.pass(30_000);
            assert!(!pc.m.is_off() || pc.m.is_waiting() || told(&pc), "seed {seed}: UAC after {uac}, window after {made}, asked {}", pc.asked());
        }
    }

    /// Windows obeys every wish within 300 ms, and the user signs in `stays` ms later. `says`: it says "locked". For an hour, or until `free`.
    fn lockouts(pc: &mut Pc, says: bool, stays: u64, mut free: impl FnMut(&mut Pc) -> bool) -> usize {
        let (mut locks, mut at, mut heard, end) = (0, None::<u64>, 0, pc.now + 3_600_000);
        while pc.now < end && !free(pc) {
            if pc.asked() > heard && at.is_none() { at = Some(pc.now + 300); }
            heard = pc.asked();
            match at {
                Some(t) if !pc.seen.secure && pc.now >= t => { (pc.seen.secure, pc.seen.locked) = (true, says); locks += 1; }
                Some(t) if pc.now >= t + stays => { (pc.seen.secure, pc.seen.locked, at) = (false, false, None); }
                _ => {}
            }
            pc.pass(50);
        }
        locks
    }

    /// Some PCs never say "locked". Their users may be locked out again a few times, but not after every sign-in for ever.
    #[test]
    fn a_pc_that_never_says_locked_lets_its_user_in() {
        for (says, silent, most) in [(true, false, 1), (true, true, 1), (false, true, 1), (false, false, TRIES as usize)] {
            let mut pc = Pc::new(false, false);
            pc.step(Event::Lock);
            pc.step(Event::Failed(1));
            pc.seen.silent = silent;
            let locks = lockouts(&mut pc, says, 10_000, |_| false);
            assert!((1..=most).contains(&locks) && !pc.m.owes(), "says {says}, silent {silent}: {locks} times");
            assert_eq!(told(&pc), !says && !silent);
        }
    }

    /// The same with the cover up, and nobody hears the message "locked" either: Hello must have the time to let the user in. He
    /// clicks 3 s after his sign-in, its window needs a second, and he needs 4 s for the PIN. `window`: ours is still there.
    #[test]
    fn a_pc_that_never_says_locked_lets_its_user_in_through_the_cover() {
        for (n, stays) in [2_000, 5_000, 10_000, 15_000, 19_000, 19_600, 28_500, 60_000].into_iter().flat_map(|s| (0..4).map(move |n| (n, s))) {
            let (window, silent) = (n < 2, n % 2 == 1);
            let mut pc = Pc::on(false);
            pc.seen.silent = silent;
            (pc.seen.exists, pc.seen.visible) = (window, window);
            if !window { pc.seen.front = THEIRS; }
            pc.step(Event::Key);
            let (mut back, mut asked) = (0u64, None::<(u64, u32)>);
            let locks = lockouts(&mut pc, false, stays, |pc| {
                back = if pc.seen.secure { 0 } else { back + 50 };
                let home = if window { OURS } else { THEIRS };
                (pc.seen.front, pc.seen.question) = match asked { Some((at, _)) if pc.now >= at + 1_000 => (HELLO, true), _ => (home, false) };
                if back == 3_000 && asked.is_none() && pc.step(Event::Key).iter().any(|d| matches!(d, Do::Ask(_))) { asked = Some((pc.now, pc.question())); }
                back >= 4_000 && asked.is_some_and(|(at, n)| pc.now >= at + 5_000 && pc.step(Event::Verified(n)).contains(&Do::Fade))
            });
            assert!(!pc.stands() && locks <= TRIES as usize + 2, "window {window}, silent {silent}, back after {stays}: {locks} times");
        }
    }

    /// Windows refuses for good. The page says what is left: Windows Hello, or without it only Windows itself.
    #[test]
    fn the_page_hears_that_there_is_no_hello() {
        let mut pc = Pc::on(true);
        pc.step(Event::Key);
        assert!(!pc.m.has_no_hello());
        pc.step(Event::Missing(1));
        assert!(pc.m.has_no_hello() && !pc.m.is_stuck());
        pc.pass(60_000);
        assert!(pc.stands() && pc.m.is_stuck() && pc.m.has_no_hello(), "the cover stays all the same");
        pc.step(Event::Key);
        let n = pc.question();
        pc.step(Event::Refused(n));
        assert!(pc.stands() && !pc.m.has_no_hello(), "one was set up meanwhile, or it was busy before");
    }

    /// A digit was pressed while nobody had the front, because the window of Hello was just coming up. Then the user cancels and thinks.
    #[test]
    fn a_key_that_went_astray_before_the_question_locks_nobody_out() {
        for after in [0, 150, 900] {
            let mut pc = Pc::on(true);
            pc.step(Event::Key);
            pc.pass(after);
            pc.seen.typed = pc.now + 1;
            pc.pass(50);
            (pc.seen.front, pc.seen.question) = (HELLO, true);
            pc.pass(5_000);
            pc.step(Event::Refused(1));
            (pc.seen.front, pc.seen.question) = (OURS, false);
            pc.out.clear();
            pc.pass(60_000);
            assert!(pc.stands() && pc.asked() == 0 && !pc.out.contains(&Do::Front), "{after}: {:?}", pc.out);
            // One that nobody hears after that counts as ever.
            pc.seen.typed = pc.now;
            pc.pass(UNHEARD + 500);
            assert_eq!(pc.asked(), 1, "{after}");
        }
    }

    // ---------- found by the reviewer of 24 Dec, 07:00 ----------
    /// Windows was asked often enough, and what came was a screen of its own that stayed for a while: its lock, but it never said so.
    /// Then nobody comes for `idle`.
    fn resting(here: bool, idle: u64) -> Pc {
        let mut pc = Pc::on(here);
        pc.step(Event::SignIn);
        for _ in 0..=TRIES {
            behind(&mut pc, 3_000, false);
            pc.seen.secure = false;
            pc.pass(100);
        }
        assert!(pc.stands() && pc.m.is_stuck());
        pc.out.clear();
        pc.pass(idle);
        assert_eq!((pc.asked(), pc.stands()), (0, true), "nobody is locked out by the clock");
        pc
    }
    /// A key, and what Windows Hello says to it.
    fn tries(pc: &mut Pc, says: fn(u32) -> Event) { if let Some(Do::Ask(n)) = pc.step(Event::Key).into_iter().find(|d| matches!(d, Do::Ask(_))) { pc.step(says(n)); } }

    /// The user signs in at Windows and finds the cover, and there is no Windows Hello to take it away. `touches`: he tries, all the time.
    #[test]
    fn a_pc_that_never_says_locked_leaves_its_user_alone_behind_the_cover() {
        for stays in [2_500, 5_000, 10_000, 30_000] {
            for (touches, silent) in [(false, false), (false, true), (true, false), (true, true)] {
                let mut pc = Pc::on(false);
                pc.seen.silent = silent;
                pc.step(Event::Key);
                let mut next = 0;
                let locks = lockouts(&mut pc, false, stays, |pc| {
                    if pc.seen.secure || (touches && pc.now >= next) { pc.seen.input = pc.now; } // his PIN there is nothing for our page
                    if touches && !pc.seen.secure && pc.now >= next {
                        (next, pc.seen.typed) = (pc.now + 1_050, pc.now);
                        tries(pc, Event::Missing);
                    }
                    false
                });
                let most = TRIES as usize + 1 + if touches { 6 } else { 0 };
                assert!(locks <= most, "back after {stays}, touches {touches}, silent {silent}: locked {locks} times in an hour");
                assert!(pc.stands() && pc.m.is_stuck(), "the cover stays, and the page says what is left");
            }
        }
    }

    /// He thinks, presses a key, and types his PIN slowly, with a hand on the mouse. `cancels`: a lock of Windows takes the question away.
    #[test]
    fn nobody_is_locked_out_while_he_types_his_pin() {
        for (window, cancels, stays) in [(true, true, 10_000), (true, false, 10_000), (false, true, 10_000), (false, false, 10_000), (true, true, 1_500)] {
            for (think, pin) in [(1_000, 3_000), (3_000, 6_500), (3_000, 7_500), (4_000, 9_000), (5_000, 12_000), (2_000, 100_000)] {
                let mut pc = Pc::on(false);
                (pc.seen.exists, pc.seen.visible) = (window, window);
                let home = if window { OURS } else { THEIRS };
                pc.seen.front = home;
                pc.step(Event::Key);
                let (mut back, mut asked) = (0u64, None::<(u64, u32)>);
                let locks = lockouts(&mut pc, false, stays, |pc| {
                    back = if pc.seen.secure { 0 } else { back + 50 };
                    if pc.seen.secure || asked.is_some() { pc.seen.input = pc.now; }
                    if pc.seen.secure && cancels { if let Some((_, n)) = asked.take() { pc.step(Event::Refused(n)); } }
                    (pc.seen.front, pc.seen.question) = match asked { Some((at, _)) if pc.now >= at + 1_000 => (HELLO, true), _ => (home, false) };
                    if back >= think && asked.is_none() && pc.step(Event::Key).iter().any(|d| matches!(d, Do::Ask(_))) { asked = Some((pc.now, pc.question())); }
                    back >= pin.min(2_000) && asked.is_some_and(|(at, n)| pc.now >= at + pin && pc.step(Event::Verified(n)).contains(&Do::Fade))
                });
                assert!(!pc.stands() && locks <= TRIES as usize + 1, "window {window}, cancels {cancels}, {think} and {pin}: locked {locks} times, in {}", !pc.stands());
            }
        }
    }

    /// What still asks Windows once it is no more asked by the clock, and within what time.
    const STILL: [Way; 14] = [
        ("another program in front", RETRY + AWAY + 200, |pc| (pc.seen.front, pc.seen.question) = (99, false)),
        ("Task Manager after Ctrl+Alt+Del", RETRY + AWAY + 200, |pc| { behind(pc, 5_000, false); pc.out.clear(); (pc.seen.secure, pc.seen.front, pc.seen.question) = (false, 99, false); }),
        ("window gone", SLOWLY + 300, |pc| (pc.seen.exists, pc.seen.visible, pc.seen.front, pc.seen.question) = (false, false, THEIRS, false)),
        ("window hidden", SLOWLY + 300, |pc| (pc.seen.visible, pc.seen.front, pc.seen.question) = (false, OURS, false)),
        ("a monitor without a cover", RETRY + SLOWLY + 300, |pc| pc.seen.gap = true),
        ("hook or helper gone", SLOWLY + 300, |pc| pc.seen.bare = true),
        ("Mac_into_pc closes", SLOWLY + 300, |pc| { pc.step(Event::Quit); }),
        ("the button for the sign-in of Windows", SLOWLY + 300, |pc| { pc.step(Event::SignIn); }),
        ("sleep", SLOWLY + 300, |pc| { pc.step(Event::Suspend); }),
        ("resume", SLOWLY + 300, |pc| { pc.step(Event::Resume); }),
        ("slept without a word", SLOWLY + 300, |pc| { pc.now += SLEPT + 1; pc.step(Event::Look); }),
        ("the clock went back", SLOWLY + 300, |pc| { pc.now -= 50_000; pc.step(Event::Look); }),
        ("session elsewhere", SLOWLY + 300, |pc| { pc.step(Event::Lost); }),
        ("Alt+F4", SLOWLY + 300, |pc| { pc.step(Event::End); }),
    ];

    #[test]
    fn a_cover_that_rests_still_ends_in_the_lock_when_something_is_wrong() {
        for (why, most, happens) in STILL {
            for asking in [false, true] {
                // `idle`: he has only just come back from a lock, or long ago. A minute with the question open locks nobody out.
                for idle in [0, 3_600_000] {
                    let mut pc = resting(true, idle);
                    if asking {
                        pc.step(Event::Key);
                        (pc.seen.front, pc.seen.question) = (HELLO, true);
                        pc.pass(60_000);
                        assert_eq!(pc.asked(), 0, "{why}");
                    }
                    happens(&mut pc);
                    let end = pc.now + most;
                    while pc.asked() == 0 && pc.now < end { pc.pass(50); }
                    assert!(pc.asked() == 1 && pc.stands(), "{why}, question open {asking}, back since {idle}: not asked, or open");
                    if why == "Mac_into_pc closes" { continue; }
                    (pc.seen.locked, pc.seen.secure) = (true, true);
                    let out = pc.step(Event::Look);
                    assert!(out.contains(&Do::Destroy) && out.last() == Some(&Do::Guard(false)), "{why}: {out:?}");
                }
            }
        }
    }

    /// So a PC that does say "locked" still gets its lock with a key, whoever kept it from that before.
    #[test]
    fn a_touch_asks_a_windows_that_rests_but_not_again_and_again() {
        type Touch = (&'static str, u64, fn(&mut Pc));
        let touches: [Touch; 6] = [
            ("no Hello", 0, |pc| tries(pc, Event::Missing)),
            ("too many wrong PINs", 0, |pc| tries(pc, Event::GaveUp)),
            ("refused three times", 0, |pc| for _ in 0..3 { tries(pc, Event::Refused); }),
            ("the question stays open", ASKING, |pc| { pc.step(Event::Key); (pc.seen.front, pc.seen.question) = (HELLO, true); }),
            ("keys that nobody hears", UNHEARD, |pc| pc.seen.typed = pc.now),
            ("a page that is dead", ANSWER, |pc| pc.seen.input = pc.now),
        ];
        for (why, after, touch) in touches {
            let mut pc = resting(false, SPARED);
            touch(&mut pc);
            pc.pass(after);
            (pc.seen.front, pc.seen.question) = (OURS, false); // its window goes with the question
            pc.pass(SLOWLY + 300);
            assert!(pc.asked() >= 1 && pc.stands(), "{why}");
            assert_eq!(pc.out.contains(&Do::Unask), after == ASKING, "{why}");
            let mut pc = resting(false, 1_000);
            touch(&mut pc);
            pc.pass(after);
            (pc.seen.front, pc.seen.question) = (OURS, false);
            pc.pass(60_000);
            assert!(pc.asked() == 0 && pc.stands(), "{why}: he has only just signed in");
        }
        // One wish for one touch, whether Windows hears it or not.
        let mut pc = resting(false, SPARED);
        tries(&mut pc, Event::Missing);
        pc.pass(60_000);
        assert_eq!(pc.asked(), 1);
        let mut pc = resting(false, SPARED);
        tries(&mut pc, Event::Missing);
        assert_eq!(lockouts(&mut pc, false, 10_000, |_| false), 1);
        // The PC wakes up, and Windows itself has the user sign in: that was the lock.
        let mut pc = resting(false, SPARED);
        pc.seen.secure = true;
        pc.step(Event::Resume);
        pc.pass(5_000);
        pc.seen.secure = false;
        pc.out.clear();
        pc.pass(60_000);
        assert_eq!(pc.asked(), 0);
    }

    /// Not even for a moment in which the front passes through another window: no other rule than before the first wish.
    #[test]
    fn a_window_that_flashes_up_locks_nobody_out() {
        let mut pc = resting(false, 5_000);
        for _ in 0..200 {
            pc.seen.front = 99;
            pc.pass(AWAY - 50);
            pc.seen.front = OURS;
            pc.pass(3_000);
        }
        assert!(pc.asked() == 0 && pc.stands(), "{}", pc.asked());
        // Something of Windows Hello that stays although no question is open is another program.
        (pc.seen.front, pc.seen.question) = (HELLO, true);
        pc.pass(AWAY + 200);
        assert_eq!(pc.asked(), 1);
    }

    /// The clock waits for the question, whatever Windows did before, and for a moment after it: he may try again.
    #[test]
    fn the_clock_waits_for_an_open_question() {
        let mut pc = Pc::on(false); // here Windows refused, and no screen came at all
        pc.step(Event::Key);
        pc.pass(60_000);
        assert!(pc.m.is_stuck());
        for mut pc in [pc, resting(false, SPARED + 1_000)] {
            tries(&mut pc, Event::Refused);
            pc.pass(1_000);
            pc.step(Event::Key);
            (pc.seen.front, pc.seen.question) = (HELLO, true);
            pc.out.clear();
            for _ in 0..100 { // the hand on the mouse is at the question, not at our page
                pc.seen.input = pc.now;
                pc.pass(1_000);
            }
            assert_eq!(pc.asked(), 0);
            let n = pc.m.lock.questions;
            pc.step(Event::Refused(n));
            (pc.seen.front, pc.seen.question) = (OURS, false);
            pc.pass(SLOWLY - 500);
            assert!(pc.asked() == 0 && pc.stands());
        }
    }

    /// Only screens that stayed say that Windows locks, and without a cover no wish rests: that Windows refuses must be said.
    #[test]
    fn a_wish_rests_only_after_screens_that_stayed_and_behind_a_cover() {
        let mut pc = Pc::on(false);
        pc.step(Event::Key);
        for _ in 0..10 { // Ctrl+Alt+Del and back
            behind(&mut pc, 1_500, false);
            pc.seen.secure = false;
            pc.pass(500);
        }
        pc.out.clear();
        pc.pass(60_000);
        assert!((5..=7).contains(&pc.asked()), "{}", pc.asked());
        let mut pc = Pc::new(false, false);
        pc.step(Event::Lock);
        pc.step(Event::Failed(1));
        for _ in 0..STAYS {
            behind(&mut pc, 3_000, false);
            pc.seen.secure = false;
            pc.pass(100);
        }
        (pc.seen.secure, pc.seen.prompt) = (true, true); // UAC in a window: he is not told yet
        pc.pass(60_000);
        assert!(pc.m.owes() && !told(&pc));
        (pc.seen.secure, pc.seen.prompt) = (false, false);
        pc.pass(SLOWLY + 200);
        assert!(told(&pc) && !pc.m.owes());
    }

    /// Made-up hours at rest: the cover stands, and a hole in it or a program before it is met as ever.
    #[test]
    fn a_hole_in_a_cover_that_rests_is_met() {
        let mut met = 0u32;
        for seed in 1..=2_000u64 {
            let mut r = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
            let mut dice = move |n: u64| { r ^= r << 13; r ^= r >> 7; r ^= r << 17; (r >> 11) % n };
            let mut pc = resting(dice(2) == 0, dice(20_000));
            let (mut hole, mut last) = (None::<u64>, pc.now);
            for _ in 0..200 {
                match dice(14) {
                    0 => pc.seen.secure = dice(3) == 0,
                    1 => (pc.seen.front, pc.seen.question) = [(OURS, false), (OURS, false), (HELLO, true), (99, false)][dice(4) as usize],
                    2 => pc.seen.gap = dice(3) == 0,
                    3 => pc.seen.bare = dice(3) == 0,
                    4 => pc.seen.silent = dice(3) == 0,
                    5 => { pc.step([Event::Key, Event::Fine, Event::SignIn, Event::End][dice(4) as usize]); }
                    6 => if pc.m.ask() == "asking" { let n = pc.m.lock.questions; pc.step([Event::Refused(n), Event::Missing(n), Event::GaveUp(n)][dice(3) as usize]); },
                    7 => (pc.seen.input, pc.seen.typed) = (pc.now, pc.now),
                    _ => {}
                }
                pc.out.clear();
                pc.pass(dice(4_000) + 1);
                if pc.asked() > 0 { last = pc.now; }
                let is = (pc.seen.front == 99 || pc.seen.gap || pc.seen.bare) && !pc.seen.secure;
                if is { hole.get_or_insert(pc.now); } else { hole = None; }
                if hole.is_some_and(|at| pc.now - at > RETRY + SLOWLY + 500) {
                    met += 1;
                    assert!(pc.now - last <= RETRY + SLOWLY + 500, "seed {seed}: {} ms without a wish", pc.now - last);
                }
                assert!(pc.stands());
            }
        }
        assert!(met > 1_000, "{met}");
    }

    /// Too many wrong PINs, perhaps those of somebody else: Windows locks, but Hello is there, and a key asks it again.
    #[test]
    fn a_question_that_gave_up_is_no_pc_without_hello() {
        let mut pc = Pc::asking();
        pc.step(Event::GaveUp(1));
        assert!(!pc.m.has_no_hello());
        pc.locks_within(0, "too many wrong PINs");
        let mut pc = Pc::asking(); // and Windows refuses
        pc.step(Event::GaveUp(1));
        (pc.seen.front, pc.seen.question) = (OURS, false);
        pc.pass(20_000);
        assert!(pc.stands() && pc.m.is_stuck() && !pc.m.has_no_hello(), "the page says that a key asks Windows Hello");
        assert!(pc.step(Event::Key).contains(&Do::Ask(2)) && pc.step(Event::Verified(2)).contains(&Do::Fade));
    }

    // ---------- found by the reviewer of 24 Dec, 07:50 ----------
    /// This PC has locked before and said so. Now its lock screen stands again.
    fn known(here: bool) -> Pc {
        let mut pc = Pc::on(here);
        pc.step(Event::SignIn);
        (pc.seen.locked, pc.seen.secure) = (true, true);
        assert!(pc.step(Event::Look).contains(&Do::Destroy));
        pc.pass(5_000);
        (pc.seen.locked, pc.seen.secure) = (false, false);
        pc.pass(60_000);
        assert!(pc.m.is_off() && pc.step(Event::Lock).contains(&Do::Make(2)));
        pc.seen.exists = true;
        pc.step(Event::Made(2, OURS));
        assert_eq!(pc.step(Event::Alive), [Do::Show, Do::Answer(true)]);
        (pc.seen.visible, pc.seen.front, pc.covered) = (true, OURS, true);
        pc.pass(2_000);
        assert!(pc.stands());
        pc
    }
    /// Windows refuses for a while, and somebody looks at Ctrl+Alt+Del again and again. From then on it would obey.
    fn weary(mut pc: Pc) -> Pc {
        pc.step(Event::SignIn);
        for _ in 0..=TRIES {
            pc.pass(1_500);
            behind(&mut pc, 3_000, true);
            pc.seen.secure = false;
            pc.pass(100);
        }
        assert!(pc.stands() && pc.m.is_stuck());
        pc.out.clear();
        pc
    }

    /// Those screens were not its lock, or it would have said so. The owner may have no Windows Hello, and the lock is what he was promised.
    #[test]
    fn a_pc_that_says_locked_is_asked_until_it_locks() {
        type Hand = (&'static str, u64, fn(&mut Pc));
        let hands: [Hand; 6] = [
            ("nobody", NEVER, |_| {}),
            ("keys, and no Hello", 3_000, |pc| { (pc.seen.input, pc.seen.typed) = (pc.now, pc.now); tries(pc, Event::Missing); }),
            ("too many wrong PINs", 5_000, |pc| tries(pc, Event::GaveUp)),
            ("wrong PINs", 5_000, |pc| tries(pc, Event::Refused)),
            ("the mouse, and the page is dead", 3_000, |pc| pc.seen.input = pc.now),
            ("Ctrl+Alt+Del once more", NEVER, |pc| { behind(pc, 3_000, false); pc.seen.secure = false; pc.out.clear(); }),
        ];
        for here in [false, true] {
            for (why, every, hand) in hands {
                let mut pc = weary(known(here));
                pc.page = !why.contains("dead");
                let (end, mut next) = (pc.now + FAILS as u64 * 5_000 + 2 * SLOWLY, 0);
                while pc.asked() == 0 && pc.now < end {
                    if pc.now >= next { next = pc.now + every; hand(&mut pc); }
                    pc.pass(50);
                }
                assert!(pc.asked() == 1 && pc.stands(), "{why}, here {here}: not asked, or open");
                (pc.seen.locked, pc.seen.secure) = (true, true);
                let out = pc.step(Event::Look);
                assert!(out.contains(&Do::Destroy) && out.last() == Some(&Do::Guard(false)), "{why}: {out:?}");
            }
        }
    }

    /// The thread that asks Windows hangs: then even such a PC cannot say it, and its user is left alone until it can again.
    #[test]
    fn a_pc_that_cannot_be_heard_is_like_one_that_never_says_it() {
        for idle in [1_000, SPARED + 1_000] {
            let mut pc = weary(known(false));
            pc.seen.silent = true;
            pc.pass(idle);
            tries(&mut pc, Event::Missing);
            pc.pass(60_000);
            assert_eq!(pc.asked(), usize::from(idle > SPARED), "{idle}");
            pc.seen.silent = false;
            pc.out.clear();
            pc.pass(SLOWLY + 300);
            assert!(pc.asked() >= 1 && pc.stands(), "{idle}: heard again");
        }
    }

    /// It said so once, and does no more. The clock goes on, but it waits for the question: whoever has Windows Hello comes in.
    #[test]
    fn a_pc_that_says_locked_no_more_still_lets_its_user_in() {
        for (think, pin) in [(1_000, 3_000), (3_000, 7_500), (5_000, 12_000), (2_000, 100_000)] {
            let mut pc = known(false);
            pc.step(Event::Key);
            let (mut back, mut asked) = (0u64, None::<(u64, u32)>);
            let locks = lockouts(&mut pc, false, 10_000, |pc| {
                back = if pc.seen.secure { 0 } else { back + 50 };
                if pc.seen.secure || asked.is_some() { pc.seen.input = pc.now; }
                if pc.seen.secure { if let Some((_, n)) = asked.take() { pc.step(Event::Refused(n)); } }
                (pc.seen.front, pc.seen.question) = match asked { Some((at, _)) if pc.now >= at + 1_000 => (HELLO, true), _ => (OURS, false) };
                if back >= think && asked.is_none() && pc.step(Event::Key).iter().any(|d| matches!(d, Do::Ask(_))) { asked = Some((pc.now, pc.question())); }
                asked.is_some_and(|(at, n)| pc.now >= at + pin && pc.step(Event::Verified(n)).contains(&Do::Fade))
            });
            assert!(!pc.stands() && locks <= TRIES as usize + 1, "{think} and {pin}: locked {locks} times, in {}", !pc.stands());
        }
    }

    /// What an earlier run has learned counts from the first lock screen on.
    #[test]
    fn what_this_pc_says_is_known_after_a_new_start() {
        for says in [false, true] {
            let mut pc = Pc::new(false, false);
            pc.m = Machine::new(false, START).knowing(says);
            let mut pc = weary(Pc::up(pc));
            pc.pass(12 * 3_600_000);
            assert_eq!((pc.asked() > 0, pc.stands()), (says, true));
        }
        // Only Windows itself is believed, not the message that any program can send.
        let mut pc = Pc::on(false);
        pc.step(Event::Locked);
        pc.pass(LOCK + 300);
        assert!(!pc.m.says_locked());
        assert!(known(false).m.says_locked());
        // A PC whose lock is only known by the message, with its screen up, is one that says it as well.
        let mut pc = Pc::on(false);
        pc.step(Event::Key);
        (pc.seen.secure, pc.seen.locked) = (true, false);
        assert!(pc.step(Event::Locked).contains(&Do::Destroy) && pc.m.says_locked());
    }

    /// Windows refuses for ten minutes, and its owner does what the page says: Ctrl+Alt+Del, a look, back again. That is no reason to
    /// forget that this PC says "locked".
    #[test]
    fn looking_at_ctrl_alt_del_does_not_make_a_pc_forgotten() {
        for seed in 1..=40u64 {
            let mut r = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
            let mut dice = |a: u64, b: u64| { r ^= r << 13; r ^= r >> 7; r ^= r << 17; a + (r >> 11) % (b - a + 1) };
            let mut pc = known(false);
            pc.step(Event::SignIn);
            let end = pc.now + 600_000;
            while pc.now < end {
                pc.pass(dice(5_000, 20_000));
                behind(&mut pc, dice(2_000, 6_000), true);
                pc.seen.secure = false;
                pc.pass(50);
            }
            assert!(pc.m.says_locked() && pc.stands(), "{seed}");
            pc.out.clear();
            pc.pass(2 * SLOWLY);
            assert!(pc.asked() > 0, "{seed}: nobody asks any more");
        }
    }

    /// It said so in an earlier run and does no more, and its user mistypes his PIN first and then needs `pin` for the right one.
    #[test]
    fn a_pc_that_has_changed_is_believed_for_a_while_only() {
        for (bad, pin) in [(1, 12_000), (3, 12_000), (4, 40_000)] {
            for wrong in [Event::GaveUp as fn(u32) -> Event, Event::Refused] {
                let mut pc = Pc::on(false);
                pc.m = pc.m.knowing(true);
                pc.step(Event::Key);
                let (mut back, mut left, mut asked) = (0u64, bad, None::<(u64, u32)>);
                let locks = lockouts(&mut pc, false, 8_000, |pc| {
                    if pc.seen.secure {
                        back = 0;
                        if let Some((_, n)) = asked.take() { pc.step(Event::Refused(n)); }
                        return false;
                    }
                    (back, pc.seen.input) = (back + 50, pc.now);
                    pc.step(Event::Fine);
                    (pc.seen.front, pc.seen.question) = match asked { Some((at, _)) if pc.now >= at + 800 => (HELLO, true), _ => (OURS, false) };
                    if back % 2_000 == 0 && asked.is_none() && pc.step(Event::Key).iter().any(|d| matches!(d, Do::Ask(_))) { asked = Some((pc.now, pc.question())); }
                    let Some((at, n)) = asked else { return false };
                    if left > 0 && pc.now >= at + 3_000 {
                        (left, asked) = (left - 1, None);
                        pc.step(wrong(n));
                    }
                    left == 0 && pc.now >= at + pin && pc.step(Event::Verified(n)).contains(&Do::Fade)
                });
                assert!(!pc.stands() && locks <= 14, "{bad} wrong, then {pin}: locked {locks} times, in {}", !pc.stands());
            }
        }
        // Nobody touches it, and there is no Windows Hello: locked out a few times more than on a PC that never says it.
        let mut pc = Pc::on(false);
        pc.m = pc.m.knowing(true);
        pc.step(Event::Key);
        let locks = lockouts(&mut pc, false, 10_000, |_| false);
        assert!(locks <= 14 && pc.stands() && !pc.m.says_locked(), "{locks}");
        // Ctrl+Alt+Del alone, one after the other, does not make it forget: no wish was made in the open meanwhile.
        let mut pc = weary(known(false));
        for _ in 0..100 {
            behind(&mut pc, 2_500, false);
            pc.seen.secure = false;
            pc.pass(300);
        }
        assert!(pc.stands() && pc.m.says_locked());
        pc.out.clear();
        pc.pass(SLOWLY + 300);
        assert_eq!(pc.asked(), 1);
    }
}
