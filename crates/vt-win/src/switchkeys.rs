//! Alt+Tab, Alt+` and Win+Tab for our own switcher and Mission Control.
//!
//! A keyboard hook on its own thread asks `Rule`, which knows nothing of Windows. Modifiers always pass, so none can get
//! stuck. A key is only swallowed when its press began while Alt or Win was down; its repeats and its release belong to it.
use crate::pump;
use std::cell::{Cell, RefCell};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::SeqCst};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, KillTimer, SetTimer, SetWindowsHookExW, UnhookWindowsHookEx, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED,
    LLKHF_UP, WH_KEYBOARD_LL,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Key {
    /// Alt+Tab (`back`: with Shift), first press and every further one. The right and left arrows too.
    Next { back: bool },
    /// Alt was let go, or Enter.
    Done,
    /// Esc while Alt is down. Also when the release of Alt went elsewhere (lock screen, a password window).
    Cancel,
    /// Win+Tab.
    Mission,
    /// Q and H while the switcher is open.
    Quit,
    Hide,
    /// Home and End while the switcher is open.
    Edge { end: bool },
    /// Alt and the key above Tab: another window of the app in front, no switcher. `back`: with Shift.
    Window { back: bool },
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Config { pub switcher: bool, pub mission: bool }

// ---------------------------------------------------------------- the rules, without Windows

const LALT: u8 = 1;
const RALT: u8 = 2;
const LWIN: u8 = 4;
const RWIN: u8 = 8;
const SHIFT: u8 = 16;
const CTRL: u8 = 32;
const ALT: u8 = LALT | RALT;
const WIN: u8 = LWIN | RWIN;

/// Repeats come at most a second apart. After a longer gap the release was lost, so a "down" is a new press.
const REPEAT_MS: u32 = 1500;

/// One keyboard event as the rules see it.
#[derive(Debug, Clone, Copy)]
struct Event {
    vk: u16,
    /// The key above Tab, whatever the layout writes on it.
    grave: bool,
    down: bool,
    /// Sent by a program, not by the keyboard.
    injected: bool,
    /// Windows says that this key was down already: its press was passed on.
    held: bool,
    /// The modifiers that are down, says Windows, from before this event.
    mods: u8,
    /// Milliseconds, wraps around.
    time: u32,
    /// The app has not answered for too long.
    hung: bool,
    /// The app closed the switcher by itself (a click).
    closed: bool,
}

#[derive(Debug, Default, PartialEq)]
struct Verdict { swallow: bool, send: Vec<Key>, /** Send the key that means nothing before this event goes on. */ mask: bool }

#[derive(Debug)]
struct Rule {
    cfg: Config,
    /// Alt and Win keys whose press we saw.
    down: u8,
    /// Swallowed presses that are not over yet, with the time of their last "down".
    eaten: Vec<(u16, u32)>,
    /// The switcher is on: its keys are ours.
    open: bool,
    /// The app was told Next and still waits for Done or Cancel.
    begun: bool,
    /// Something was swallowed while a modifier was down: alone, its release would open a menu, Start or change the keyboard.
    owed: bool,
    /// The key that means nothing was sent since the Windows key went down: once is enough for each press of it.
    masked: bool,
}

fn modifier(vk: u16) -> u8 {
    match VIRTUAL_KEY(vk) {
        VK_LMENU | VK_MENU => LALT,
        VK_RMENU => RALT,
        VK_LWIN => LWIN,
        VK_RWIN => RWIN,
        VK_LSHIFT | VK_RSHIFT | VK_SHIFT => SHIFT,
        VK_LCONTROL | VK_RCONTROL | VK_CONTROL => CTRL,
        _ => 0,
    }
}

impl Rule {
    fn new(cfg: Config) -> Rule { Rule { cfg, down: 0, eaten: Vec::with_capacity(8), open: false, begun: false, owed: false, masked: false } }

    /// False for all ordinary typing, which then costs nothing.
    fn cares(&self, vk: u16) -> bool { vk == VK_TAB.0 || modifier(vk) & (ALT | WIN) != 0 || self.down != 0 || self.begun || !self.eaten.is_empty() }

    /// Alt and Win keys that Windows does not know as down (any more) are not down for us either.
    fn sync(&mut self, mods: u8, send: &mut Vec<Key>) {
        self.down &= mods;
        if self.down & ALT == 0 && self.begun { self.end(Key::Cancel, send); }
        if self.down == 0 { self.owed = false; }
    }

    fn end(&mut self, how: Key, send: &mut Vec<Key>) {
        (self.open, self.begun) = (false, false);
        send.push(how);
    }

    fn on(&mut self, e: Event) -> Verdict {
        let mut v = Verdict::default();
        if e.injected { return v; }
        if e.closed { self.open = false; }
        let own = modifier(e.vk);
        self.sync(e.mods | own, &mut v.send);
        if own != 0 {
            if !e.down && self.owed && own != CTRL && !(own & WIN != 0 && self.masked) { self.mask(&mut v); }
            let own = own & (ALT | WIN);
            if own & WIN != 0 && e.down && !e.held { self.masked = false; }
            if e.down {
                // Held already and we did not see it: we do not know what came before.
                if !e.held { self.down |= own; }
            } else {
                self.down &= !own;
                if self.down & ALT == 0 && self.begun { self.end(Key::Done, &mut v.send); }
                if self.down == 0 { self.owed = false; }
            }
            return v;
        }
        let eaten = self.eaten.iter().position(|(vk, _)| *vk == e.vk);
        if e.held {
            // Its press was passed on, so all the rest is too. A swallowed press of the same key ended where we heard
            // nothing, in a window of an administrator for one.
            if let Some(i) = eaten { self.eaten.swap_remove(i); }
            return v;
        }
        if !e.down {
            if let Some(i) = eaten { self.eaten.swap_remove(i); v.swallow = true; }
            return v;
        }
        if let Some(i) = eaten {
            if e.time.wrapping_sub(self.eaten[i].1) < REPEAT_MS {
                self.eaten[i].1 = e.time;
                v.swallow = true;
                if self.open && !e.hung { v.send.extend(step(e)); }
                return v;
            }
            self.eaten.swap_remove(i);
        }
        if e.hung {
            if self.begun { self.end(Key::Cancel, &mut v.send); }
            return v;
        }
        let (alt, win) = (self.down & ALT != 0, self.down & WIN != 0);
        if self.open {
            match VIRTUAL_KEY(e.vk) {
                VK_TAB | VK_LEFT | VK_RIGHT => v.send.extend(step(e)),
                VK_UP | VK_DOWN => {}
                VK_HOME | VK_END => v.send.push(Key::Edge { end: e.vk == VK_END.0 }),
                _ if e.grave => v.send.extend(step(e)),
                VK_Q => v.send.push(Key::Quit),
                VK_H => v.send.push(Key::Hide),
                VK_ESCAPE => self.end(Key::Cancel, &mut v.send),
                VK_RETURN => self.end(Key::Done, &mut v.send),
                _ => return v,
            }
        } else if e.vk == VK_TAB.0 && self.cfg.switcher && alt && !win && e.mods & CTRL == 0 {
            (self.open, self.begun) = (true, true);
            v.send.extend(step(e));
        } else if e.vk == VK_TAB.0 && self.cfg.mission && win && !alt && e.mods & (CTRL | SHIFT) == 0 {
            v.send.push(Key::Mission);
        // Only the left Alt: the right one is AltGr on many keyboards, and types something with this key.
        } else if e.grave && self.cfg.switcher && self.down == LALT && e.mods & (RALT | CTRL) == 0 {
            v.send.push(Key::Window { back: e.mods & SHIFT != 0 });
        } else {
            return v;
        }
        self.eaten.push((e.vk, e.time));
        self.owed = true;
        v.swallow = true;
        // Not only when Windows is let go: by then the other keyboard hook (hook.rs) may be asked before this one, and
        // would take Windows for pressed alone.
        if win && !self.masked { self.mask(&mut v); }
        v
    }

    fn mask(&mut self, v: &mut Verdict) {
        v.mask = true;
        self.masked |= self.down & WIN != 0;
    }
}

fn step(e: Event) -> Option<Key> {
    match VIRTUAL_KEY(e.vk) {
        VK_TAB => Some(Key::Next { back: e.mods & SHIFT != 0 }),
        VK_RIGHT => Some(Key::Next { back: false }),
        VK_LEFT => Some(Key::Next { back: true }),
        _ if e.grave => Some(Key::Next { back: true }),
        _ => None,
    }
}

// ---------------------------------------------------------------- does the app answer?

const PATIENCE_MS: u64 = 200;
/// A key that waited longer than this is no longer what the user wants.
const LATE: Duration = Duration::from_secs(1);

struct Answers { start: Instant, sent: AtomicU32, answered: AtomicU32, since: AtomicU64, closed: AtomicBool }
impl Answers {
    fn new() -> Answers { Answers { start: Instant::now(), sent: AtomicU32::new(0), answered: AtomicU32::new(0), since: AtomicU64::new(0), closed: AtomicBool::new(false) } }
    fn now(&self) -> u64 { self.start.elapsed().as_millis() as u64 }
    fn waiting(&self) -> bool { self.sent.load(SeqCst) != self.answered.load(SeqCst) }
    fn sent(&self) {
        if !self.waiting() { self.since.store(self.now(), SeqCst); }
        self.sent.fetch_add(1, SeqCst);
    }
    fn answered(&self) {
        self.since.store(self.now(), SeqCst);
        self.answered.fetch_add(1, SeqCst);
    }
    fn hung(&self) -> bool { self.waiting() && self.now().saturating_sub(self.since.load(SeqCst)) > PATIENCE_MS }
}

/// The key above Tab. On a Japanese keyboard it turns the Japanese input on and off, also with Alt: there it stays what it is.
fn is_grave(vk: u16, scan: u32) -> bool { scan == 0x29 && !matches!(vk, 0x19 | 0xF3 | 0xF4) }

/// What to tell the app about a key that waited for `age`. Never switch to another app seconds after the fact.
fn still_meant(key: Key, age: Duration) -> Option<Key> {
    match key {
        _ if age <= LATE => Some(key),
        Key::Mission | Key::Window { .. } => None,
        _ => Some(Key::Cancel),
    }
}

// ---------------------------------------------------------------- the hook itself

struct State { rule: Rule, keys: mpsc::Sender<(Key, Instant)>, answers: Arc<Answers> }

thread_local! {
    /// These live on the hook thread only; Windows calls the hook there.
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static HOOK: Cell<Option<HHOOK>> = const { Cell::new(None) };
    /// Runs while the switcher is open.
    static LOOKING: Cell<Option<usize>> = const { Cell::new(None) };
}

/// Windows takes a hook away without a word when one answer took too long, so it is set anew now and then. The rules keep
/// their state, and no key can come in between, because keys only arrive while this thread waits for messages.
const RENEW_MS: u32 = 2 * 60 * 1000;
/// How often to look whether Alt is still down: its release may go to the lock screen.
const LOOK_MS: u32 = 250;

fn set_hook() -> windows::core::Result<()> {
    let module = unsafe { GetModuleHandleW(None) }?;
    let new = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), Some(module.into()), 0) }?;
    if let Some(old) = HOOK.replace(Some(new)) { let _ = unsafe { UnhookWindowsHookEx(old) }; }
    Ok(())
}
unsafe extern "system" fn renew(_: HWND, _: u32, _: usize, _: u32) { let _ = set_hook(); }

unsafe extern "system" fn look(_: HWND, _: u32, _: usize, _: u32) {
    with_state(|s| {
        let mut send = Vec::new();
        s.rule.sync(modifiers(), &mut send);
        tell(s, send);
    });
}

/// None when the state is in use (Windows calls the hook again while we send a key) or gone.
fn with_state<T>(f: impl FnOnce(&mut State) -> T) -> Option<T> {
    let r = STATE.try_with(|c| c.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f))).ok().flatten();
    let begun = STATE.try_with(|c| c.try_borrow().is_ok_and(|s| s.as_ref().is_some_and(|s| s.rule.begun))).unwrap_or(false);
    match (begun, LOOKING.get()) {
        (true, None) => LOOKING.set(Some(unsafe { SetTimer(None, 0, LOOK_MS, Some(look)) }).filter(|id| *id != 0)),
        (false, Some(id)) => {
            let _ = unsafe { KillTimer(None, id) };
            LOOKING.set(None);
        }
        _ => {}
    }
    r
}

/// False when nobody listens any more.
fn tell(s: &State, keys: Vec<Key>) -> bool {
    keys.into_iter().all(|key| {
        s.answers.sent();
        s.keys.send((key, Instant::now())).is_ok()
    })
}

struct Installed(usize);
impl Drop for Installed {
    fn drop(&mut self) {
        for id in [Some(self.0), LOOKING.take()].into_iter().flatten() { let _ = unsafe { KillTimer(None, id) }; }
        if let Some(hook) = HOOK.take() { let _ = unsafe { UnhookWindowsHookEx(hook) }; }
        // Also drops the sender, which ends the delivery thread.
        let _ = STATE.try_with(|s| s.try_borrow_mut().map(|mut s| s.take()));
    }
}

fn is_down(vk: VIRTUAL_KEY) -> bool { unsafe { GetAsyncKeyState(vk.0 as i32) < 0 } }
fn modifiers() -> u8 {
    [(VK_LMENU, LALT), (VK_RMENU, RALT), (VK_LWIN, LWIN), (VK_RWIN, RWIN), (VK_SHIFT, SHIFT), (VK_CONTROL, CTRL)]
        .into_iter().filter(|(vk, _)| is_down(*vk)).fold(0, |all, (_, bit)| all | bit)
}

/// Press and release a key that means nothing. Windows then sees "Alt + something" and opens no menu, no Start.
fn mask() {
    let key = |flags| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), dwFlags: flags, ..Default::default() } } };
    let _ = unsafe { SendInput(&[key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32) };
}

/// True when the event must not reach other programs.
fn handle(k: &KBDLLHOOKSTRUCT) -> bool {
    let (vk, injected) = (k.vkCode as u16, k.flags.contains(LLKHF_INJECTED));
    if injected { return false; }
    let v = with_state(|s| {
        if !s.rule.cares(vk) { return Verdict::default(); }
        let mut v = s.rule.on(Event {
            vk, injected, grave: is_grave(vk, k.scanCode), down: !k.flags.contains(LLKHF_UP), held: is_down(VIRTUAL_KEY(vk)), mods: modifiers(), time: k.time,
            hung: s.answers.hung(), closed: s.answers.closed.swap(false, SeqCst),
        });
        if !tell(s, std::mem::take(&mut v.send)) { v.swallow = false; }
        v
    }).unwrap_or_default();
    // Outside the borrow: Windows calls this hook again for the masking key.
    if v.mask { mask(); }
    v.swallow
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && lparam.0 != 0 {
        // SAFETY: for HC_ACTION Windows passes a KBDLLHOOKSTRUCT that is valid during this call.
        if handle(unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) }) { return LRESULT(1); }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// While it lives these keys are ours. Dropping it gives them back to Windows.
pub struct Keys { stop: Box<dyn Fn() + Send + Sync>, answers: Arc<Answers> }
impl Keys {
    /// The switcher went away without a key (a click): Q, H and the arrows belong to the app in front again.
    pub fn closed(&self) { self.answers.closed.store(true, SeqCst); }
}
impl Drop for Keys { fn drop(&mut self) { (self.stop)() } }

/// `on_key` runs on a thread of its own, one key after the other. Its return is the answer: when that takes longer than
/// 200 ms the keys go to Windows from the next press on, until it has caught up.
pub fn install(cfg: Config, on_key: impl Fn(Key) + Send + Sync + 'static) -> Result<Keys, String> {
    let answers = Arc::new(Answers::new());
    if !cfg.switcher && !cfg.mission { return Ok(Keys { stop: Box::new(|| {}), answers }); }
    let (keys, inbox) = mpsc::channel::<(Key, Instant)>();
    let stopped = Arc::new(AtomicBool::new(false));
    let (silent, done) = (stopped.clone(), answers.clone());
    // Ends when the hook thread drops its sender. Not joined: on_key may be the one dropping the Keys.
    std::thread::Builder::new()
        .name("mac_into_pc switch keys".into())
        .spawn(move || {
            for (key, at) in inbox {
                if let Some(key) = still_meant(key, at.elapsed()).filter(|_| !silent.load(SeqCst)) {
                    let _ = catch_unwind(AssertUnwindSafe(|| on_key(key)));
                }
                done.answered();
            }
        })
        .map_err(|e| format!("could not start the key thread: {e}"))?;
    let theirs = answers.clone();
    let stop = pump::spawn("mac_into_pc switcher keyboard", move || {
        // Every key press on the PC waits for this thread, so it goes first.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
        STATE.with(|s| *s.borrow_mut() = Some(State { rule: Rule::new(cfg), keys, answers: theirs }));
        set_hook().map_err(|e| format!("cannot install the keyboard hook: {e}"))?;
        Ok(Installed(unsafe { SetTimer(None, 0, RENEW_MS, Some(renew)) }))
    })?;
    Ok(Keys { stop: Box::new(move || { stopped.store(true, SeqCst); stop(); }), answers })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    const BOTH: Config = Config { switcher: true, mission: true };
    const TAB: u16 = VK_TAB.0;
    const LA: u16 = VK_LMENU.0;
    const RA: u16 = VK_RMENU.0;
    const LW: u16 = VK_LWIN.0;
    const SH: u16 = VK_LSHIFT.0;
    const CT: u16 = VK_LCONTROL.0;
    const ESC: u16 = VK_ESCAPE.0;
    const GRAVE: u16 = VK_OEM_3.0;
    const ON: Key = Key::Next { back: false };
    const BACK: Key = Key::Next { back: true };

    /// A keyboard, our rules and the Windows behind them. `known`: what Windows and the apps believe to be down.
    /// `away`: our hook hears nothing, as in the window of an administrator.
    struct Desk { away: bool, rule: Rule, known: HashSet<u16>, time: u32, hung: bool, closed: bool, sent: Vec<Key>, masks: Vec<u16> }
    impl Desk {
        fn new(cfg: Config) -> Desk { Desk { away: false, rule: Rule::new(cfg), known: HashSet::new(), time: u32::MAX - 500, hung: false, closed: false, sent: vec![], masks: vec![] } }
        fn mods(&self) -> u8 { self.known.iter().fold(0, |all, vk| all | modifier(*vk)) }
        /// True when it was swallowed.
        fn key(&mut self, vk: u16, down: bool) -> bool {
            self.time = self.time.wrapping_add(30);
            let e = Event { vk, grave: vk == GRAVE, down, injected: false, held: self.known.contains(&vk), mods: self.mods(), time: self.time, hung: self.hung, closed: std::mem::take(&mut self.closed) };
            let v = if !self.away && self.rule.cares(vk) { self.rule.on(e) } else { Verdict::default() };
            self.sent.extend(v.send);
            if v.mask { self.masks.push(vk); }
            if !v.swallow { if down { self.known.insert(vk); } else { self.known.remove(&vk); } }
            v.swallow
        }
        fn press(&mut self, vk: u16) -> bool { self.key(vk, true) }
        fn release(&mut self, vk: u16) -> bool { self.key(vk, false) }
        fn tap(&mut self, vk: u16) -> (bool, bool) { (self.press(vk), self.release(vk)) }
        fn look(&mut self) { let m = self.mods(); self.rule.sync(m, &mut self.sent); }
        fn told(&mut self) -> Vec<Key> { std::mem::take(&mut self.sent) }
    }

    #[test]
    fn alt_tab_is_ours_and_alt_is_passed_on() {
        let mut d = Desk::new(BOTH);
        assert!(!d.press(LA));
        assert_eq!(d.tap(TAB), (true, true));
        assert_eq!(d.tap(TAB), (true, true));
        assert!(!d.release(LA));
        assert_eq!(d.told(), [ON, ON, Key::Done]);
        assert_eq!(d.masks, [LA], "no menu bar opens");
        assert!(d.known.is_empty());
        // Alt alone, and Tab alone, are nobody's business.
        assert_eq!((d.tap(LA), d.tap(TAB)), ((false, false), (false, false)));
        assert!(d.told().is_empty() && d.masks.len() == 1);
    }

    #[test]
    fn shift_goes_back_and_does_not_change_the_keyboard_language() {
        let mut d = Desk::new(BOTH);
        d.press(LA); d.press(SH); d.tap(TAB); d.release(SH); d.tap(TAB); d.release(LA);
        assert_eq!(d.told(), [BACK, ON, Key::Done]);
        assert_eq!(d.masks, [SH, LA]);
    }

    #[test]
    fn what_stays_with_windows() {
        let mut d = Desk::new(BOTH);
        d.press(LA);
        assert_eq!((d.tap(ESC), d.tap(VK_F4.0), d.tap(VK_SPACE.0), d.tap(b'Q' as u16)), ((false, false), (false, false), (false, false), (false, false)));
        d.release(LA);
        for first in [LA, RA] {
            d.press(CT); d.press(first);
            assert_eq!(d.tap(TAB), (false, false), "Ctrl+Alt+Tab and AltGr+Tab");
            d.release(first); d.release(CT);
        }
        for other in [CT, SH, LA] {
            d.press(LW); d.press(other);
            assert_eq!(d.tap(TAB), (false, false), "Win and another modifier");
            d.release(other); d.release(LW);
        }
        assert!(d.told().is_empty() && d.masks.is_empty() && d.known.is_empty());
    }

    #[test]
    fn the_keys_of_the_open_sheet() {
        let mut d = Desk::new(BOTH);
        d.press(LA); d.tap(TAB); d.told();
        for (vk, key) in [(VK_RIGHT.0, Some(ON)), (VK_LEFT.0, Some(BACK)), (VK_UP.0, None), (VK_DOWN.0, None), (VK_HOME.0, Some(Key::Edge { end: false })), (VK_END.0, Some(Key::Edge { end: true })), (GRAVE, Some(BACK)), (VK_Q.0, Some(Key::Quit)), (VK_H.0, Some(Key::Hide))] {
            assert_eq!(d.tap(vk), (true, true));
            assert_eq!(d.told(), Vec::from_iter(key));
        }
        assert_eq!(d.tap(VK_F4.0), (false, false));
        // Q does not repeat: one press closes one app.
        d.press(VK_Q.0); d.press(VK_Q.0); d.press(VK_Q.0); d.release(VK_Q.0);
        assert_eq!(d.told(), [Key::Quit]);
        assert_eq!(d.tap(ESC), (true, true));
        assert_eq!(d.tap(VK_Q.0), (false, false), "closed: the keys are free");
        // Still holding Alt, once more; Enter opens.
        d.tap(TAB);
        assert_eq!(d.tap(VK_RETURN.0), (true, true));
        d.release(LA);
        assert_eq!(d.told(), [Key::Cancel, ON, Key::Done]);
        assert_eq!(d.masks, [LA]);
    }

    #[test]
    fn the_key_above_tab_goes_through_the_windows_of_one_app() {
        let mut d = Desk::new(BOTH);
        d.press(LA);
        assert_eq!((d.tap(GRAVE), d.tap(GRAVE)), ((true, true), (true, true)));
        d.press(SH); d.tap(GRAVE); d.release(SH);
        d.release(LA);
        let (on, back) = (Key::Window { back: false }, Key::Window { back: true });
        assert_eq!(d.told(), [on, on, back], "no sheet begins, so none has to end");
        assert_eq!(d.masks, [SH, LA], "no menu bar opens, the keyboard language stays");
        // Held down it changes the window once.
        d.press(LA); d.press(GRAVE); d.press(GRAVE); d.press(GRAVE); d.release(LA);
        assert!(d.press(GRAVE) && d.release(GRAVE), "the rest of that press writes nothing");
        assert_eq!(d.told(), [on]);
        // While the sheet is open: one to the left, also when it repeats, and with Shift.
        d.press(LA); d.tap(TAB); d.press(GRAVE); d.press(GRAVE); d.release(GRAVE); d.press(SH); d.tap(GRAVE); d.release(SH); d.release(LA);
        assert_eq!(d.told(), [ON, BACK, BACK, BACK, Key::Done]);
        assert!(d.known.is_empty());
    }

    #[test]
    fn the_key_above_tab_stays_a_letter() {
        let mut d = Desk::new(BOTH);
        assert_eq!(d.tap(GRAVE), (false, false));
        for others in [&[RA][..], &[CT, RA], &[CT, LA], &[LA, RA], &[LW], &[LW, LA], &[SH], &[CT]] {
            for k in others { d.press(*k); }
            assert_eq!(d.tap(GRAVE), (false, false), "{others:?}");
            for k in others { d.release(*k); }
        }
        assert!(d.told().is_empty() && d.masks.is_empty() && d.known.is_empty());
        let mut only = Desk::new(Config { switcher: false, mission: true });
        only.press(LA);
        assert_eq!(only.tap(GRAVE), (false, false), "Alt + Tab is that of Windows, so this is too");
        d.press(LA);
        d.hung = true;
        assert_eq!(d.tap(GRAVE), (false, false), "nobody would answer");
        // By its place, not by what is written on it; and not where it turns the Japanese input on.
        assert!(is_grave(GRAVE, 0x29) && is_grave(VK_OEM_5.0, 0x29) && !is_grave(GRAVE, 0x28));
        assert!([0x19, 0xF3, 0xF4].iter().all(|vk| !is_grave(*vk, 0x29)));
    }

    #[test]
    fn tab_repeats_and_outlives_alt() {
        let mut d = Desk::new(BOTH);
        d.press(LA); d.press(TAB); d.press(TAB); d.press(TAB);
        assert_eq!(d.told(), [ON, ON, ON]);
        d.release(LA);
        assert_eq!(d.told(), [Key::Done]);
        assert!(d.press(TAB) && d.press(TAB), "the rest of that press does not reach the new app");
        assert!(d.release(TAB) && d.told().is_empty());
        assert_eq!(d.tap(TAB), (false, false));
        // Its release was lost: the next press long after is a new one, and gets its release.
        d.press(LA); d.press(TAB); d.release(LA); d.told();
        d.time = d.time.wrapping_add(4000);
        assert_eq!(d.tap(TAB), (false, false));
        assert!(d.known.is_empty());
    }

    #[test]
    fn win_tab_opens_mission_control_once() {
        let mut d = Desk::new(BOTH);
        d.press(LW);
        assert!(d.press(TAB) && d.press(TAB) && d.release(TAB));
        d.release(LW);
        assert_eq!((d.told(), d.masks.clone()), (vec![Key::Mission], vec![TAB]), "Start stays closed, and one key is enough for that");
        d.press(LW); d.tap(TAB); d.tap(TAB); d.release(LW); d.tap(LW);
        assert_eq!((d.told(), d.masks.clone()), (vec![Key::Mission; 2], vec![TAB; 2]), "once for each press of Windows");
        let mut off = Desk::new(Config { switcher: true, mission: false });
        off.press(LW);
        assert_eq!(off.tap(TAB), (false, false));
        off.release(LW);
        let mut only = Desk::new(Config { switcher: false, mission: true });
        only.press(LA);
        assert_eq!(only.tap(TAB), (false, false));
        assert!(only.told().is_empty() && off.told().is_empty() && off.masks.is_empty());
    }

    #[test]
    fn win_while_the_sheet_is_open_opens_nothing() {
        let mut d = Desk::new(BOTH);
        d.press(LA); d.tap(TAB);
        assert_eq!(d.tap(LW), (false, false));
        d.tap(TAB); d.release(LA);
        assert_eq!(d.told(), [ON, ON, Key::Done]);
        assert_eq!(d.masks, [LW, LA]);
        let mut d = Desk::new(BOTH);
        d.press(LA); d.tap(TAB); d.press(LW); d.tap(TAB); d.tap(TAB); d.release(LW); d.release(LA);
        assert_eq!(d.masks, [TAB, LA]);
    }

    /// Enter chooses the window of an administrator, where the hook hears nothing until that window is left again.
    #[test]
    fn a_press_while_the_hook_is_away_gets_its_release() {
        for (key, pause) in [(TAB, 0), (VK_RETURN.0, 0), (TAB, 60_000), (VK_RETURN.0, 60_000)] {
            let mut d = Desk::new(BOTH);
            d.press(LA); d.press(TAB);
            if key != TAB { d.release(TAB); assert!(d.press(key)); }
            d.release(LA);
            d.away = true;
            d.release(key);
            d.time = d.time.wrapping_add(pause);
            d.press(key);
            d.away = false;
            assert!(!d.press(key), "a repeat of what was passed on");
            assert!(!d.release(key) && d.known.is_empty() && d.rule.eaten.is_empty());
        }
    }

    #[test]
    fn nothing_gets_stuck_when_the_hook_is_away_for_a_while() {
        let mut seed = 0x1234_5678_9ABC_DEF1u64;
        let mut rnd = move |n: u64| { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; seed % n };
        let keys = [LA, LA, TAB, TAB, TAB, LW, SH, CT, RA, VK_RETURN.0, VK_Q.0, GRAVE, b'A' as u16];
        let mut gaps = 0;
        for _ in 0..200_000 {
            let (mut d, mut fingers, mut was_away) = (Desk::new(BOTH), Vec::<u16>::new(), false);
            for _ in 0..rnd(20) + 4 {
                match rnd(14) {
                    0 => { d.away = !d.away; was_away = true; continue; }
                    1 => { d.time = d.time.wrapping_add(3000); continue; }
                    2 => { d.look(); continue; }
                    _ => {}
                }
                let vk = keys[rnd(keys.len() as u64) as usize];
                let down = !fingers.contains(&vk) || (fingers.last() == Some(&vk) && rnd(3) == 0);
                if !down { fingers.retain(|f| *f != vk); } else if !fingers.contains(&vk) { fingers.push(vk); }
                assert!(!d.key(vk, down) || modifier(vk) == 0);
            }
            gaps += was_away as u32;
            d.away = rnd(2) == 0;
            for vk in fingers { d.key(vk, false); }
            assert!(d.known.is_empty(), "still down for Windows: {:?}", d.known);
            d.look();
            assert!(!d.rule.begun && !d.rule.open && d.rule.down == 0);
        }
        println!("{gaps} runs with gaps");
    }

    #[test]
    fn both_alt_keys() {
        let mut d = Desk::new(BOTH);
        d.press(LA); d.press(RA); d.tap(TAB); d.release(LA);
        assert_eq!(d.told(), [ON], "one is still down");
        d.release(RA);
        assert_eq!(d.told(), [Key::Done]);
    }

    #[test]
    fn a_release_that_went_to_the_lock_screen_ends_it() {
        let mut d = Desk::new(BOTH);
        d.press(LA); d.tap(TAB);
        d.look();
        assert_eq!(d.told(), [ON], "Alt is down: it stays");
        d.known.clear();
        d.look();
        assert_eq!(d.told(), [Key::Cancel]);
        assert_eq!(d.tap(TAB), (false, false));
        // Noticed by the next key instead of the clock.
        d.press(LA); d.tap(TAB); d.told();
        d.known.clear();
        assert_eq!(d.tap(VK_Q.0), (false, false));
        assert_eq!(d.told(), [Key::Cancel]);
    }

    #[test]
    fn an_app_that_hangs_gives_the_keys_back() {
        let mut d = Desk::new(BOTH);
        d.press(LA); d.press(TAB);
        d.hung = true;
        assert!(d.press(TAB) && d.release(TAB), "this press is still ours, to its end");
        assert_eq!(d.told(), [ON]);
        assert_eq!(d.tap(TAB), (false, false));
        assert_eq!(d.told(), [Key::Cancel]);
        d.release(LA);
        assert!(d.told().is_empty() && d.known.is_empty());
        d.hung = false;
        d.press(LA);
        assert_eq!(d.tap(TAB), (true, true));
    }

    #[test]
    fn closed_by_a_click() {
        let mut d = Desk::new(BOTH);
        d.press(LA); d.tap(TAB); d.told();
        d.closed = true;
        assert_eq!(d.tap(VK_Q.0), (false, false));
        assert_eq!(d.tap(TAB), (true, true), "Tab opens it again");
        d.release(LA);
        assert_eq!(d.told(), [ON, Key::Done]);
    }

    #[test]
    fn started_while_alt_is_down_and_keys_of_programs() {
        let mut d = Desk::new(BOTH);
        d.known.insert(LA);
        d.press(LA);
        assert_eq!(d.tap(TAB), (false, false), "Alt was down before we came");
        d.release(LA);
        let e = Event { vk: LA, grave: false, down: true, injected: true, held: false, mods: 0, time: 0, hung: false, closed: false };
        assert_eq!((d.rule.on(e), d.rule.down), (Verdict::default(), 0));
        d.press(LA);
        assert_eq!(d.rule.on(Event { vk: TAB, mods: LALT, ..e }), Verdict::default());
    }

    #[test]
    fn answers_and_late_keys() {
        let a = Answers::new();
        assert!(!a.hung());
        a.sent();
        assert!(!a.hung());
        std::thread::sleep(Duration::from_millis(PATIENCE_MS + 30));
        assert!(a.hung());
        a.sent(); a.answered();
        assert!(!a.hung(), "it moves");
        a.answered();
        assert!(!a.waiting());
        let old = LATE * 2;
        assert_eq!((still_meant(ON, old), still_meant(Key::Done, old), still_meant(Key::Mission, old)), (Some(Key::Cancel), Some(Key::Cancel), None));
        assert_eq!(still_meant(Key::Window { back: false }, old), None);
        assert_eq!(still_meant(Key::Done, Duration::ZERO), Some(Key::Done));
    }

    /// 200,000 sequences of up to 24 random events, with lost releases, a hanging app, clicks and long pauses.
    #[test]
    fn nothing_ever_gets_stuck() {
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut rnd = move |n: u64| { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; seed % n };
        let keys = [LA, RA, LW, VK_RWIN.0, SH, CT, TAB, TAB, TAB, ESC, VK_Q.0, VK_H.0, VK_LEFT.0, VK_RETURN.0, VK_F4.0, GRAVE, VK_HOME.0, b'A' as u16];
        let (mut events, mut swallowed, start) = (0u64, 0u64, Instant::now());
        for n in 0..200_000 {
            let mut d = Desk::new(match n % 4 { 0 => Config { switcher: true, mission: false }, 1 => Config { switcher: false, mission: true }, _ => BOTH });
            let mut fingers: Vec<u16> = vec![];
            // Presses that were swallowed from their beginning on.
            let mut ours: HashSet<u16> = HashSet::new();
            for _ in 0..rnd(24) + 2 {
                match rnd(60) {
                    0 => { fingers.clear(); d.known.clear(); continue; } // locked: every release goes elsewhere
                    1 => { d.hung = !d.hung; continue; }
                    2 => { d.closed = true; continue; }
                    3 => { d.time = d.time.wrapping_add(5000); continue; }
                    4 => { d.look(); continue; }
                    _ => {}
                }
                let vk = keys[rnd(keys.len() as u64) as usize];
                let repeat = fingers.last() == Some(&vk) && rnd(3) == 0;
                let down = repeat || !fingers.contains(&vk);
                let (was_known, held) = (d.known.contains(&vk), d.mods() & (ALT | WIN) != 0);
                let gone = d.key(vk, down);
                events += 1; swallowed += gone as u64;
                assert!(!gone || modifier(vk) == 0, "a modifier always passes");
                if down && !repeat {
                    fingers.push(vk);
                    if gone { assert!(held || ours.contains(&vk), "swallowed without Alt or Win"); ours.insert(vk); } else { ours.remove(&vk); }
                } else if gone {
                    assert!(ours.contains(&vk), "the rest of a press that had begun with Alt or Win");
                    assert!(!was_known, "its press was passed on, so its release must be too");
                }
                if !down { fingers.retain(|f| *f != vk); ours.remove(&vk); }
            }
            for vk in fingers.clone() { d.key(vk, false); }
            assert!(d.known.is_empty(), "still down for Windows: {:?}", d.known);
            d.look();
            assert!(!d.rule.begun && !d.rule.open && d.rule.down == 0);
            // Every opening has an end.
            let ends = d.sent.iter().rposition(|k| matches!(k, Key::Done | Key::Cancel));
            let last = d.sent.iter().rposition(|k| matches!(k, Key::Next { .. }));
            assert!(last <= ends, "{:?}", d.sent);
        }
        let each = start.elapsed().as_nanos() as u64 / events;
        println!("{events} events, {swallowed} swallowed, {each} ns each");
    }

    /// With both keys off for the rules there is no hook; with them on it comes and goes, and no key is sent.
    #[test]
    fn it_installs_renews_and_stops_at_once() {
        assert!(install(Config { switcher: false, mission: false }, |_| {}).is_ok());
        let keys = install(Config { switcher: false, mission: true }, |_| {});
        assert!(keys.is_ok());
        let start = Instant::now();
        drop(keys);
        assert!(start.elapsed() < Duration::from_secs(1));
        let start = Instant::now();
        for _ in 0..1000 { std::hint::black_box(modifiers()); }
        println!("asking for the modifiers takes {} ns", start.elapsed().as_nanos() / 1000);
    }

    /// Alt+Tab is under way while the hook is set anew: the rules go on where they were.
    #[test]
    fn a_new_hook_in_the_middle_forgets_nothing() {
        let (keys, inbox) = mpsc::channel();
        let mut rule = Rule::new(BOTH);
        (rule.down, rule.open, rule.begun, rule.owed) = (LALT, true, true, true);
        rule.eaten.push((TAB, 0));
        STATE.with(|s| *s.borrow_mut() = Some(State { rule, keys, answers: Arc::new(Answers::new()) }));
        assert!(set_hook().is_ok() && set_hook().is_ok());
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let r = &mut s.as_mut().expect("still there").rule;
            assert!(r.begun && r.eaten == [(TAB, 0)]);
            let up = |vk| Event { vk, grave: false, down: false, injected: false, held: vk == LA, mods: LALT, time: 50, hung: false, closed: false };
            assert!(r.on(up(TAB)).swallow);
            assert_eq!(r.on(up(LA)), Verdict { swallow: false, send: vec![Key::Done], mask: true });
        });
        drop(Installed(0));
        assert!(HOOK.get().is_none() && inbox.recv().is_err(), "nobody is left to send keys");
    }
}
