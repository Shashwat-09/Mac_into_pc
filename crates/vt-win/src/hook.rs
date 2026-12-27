use crate::{pump, sys};
use std::cell::{Cell, RefCell};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
    VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetAncestor, GetForegroundWindow, GetGUIThreadInfo, KillTimer, SetTimer, SetWindowsHookExW,
    UnhookWindowsHookEx,
    GA_PARENT, GUITHREADINFO, GUI_INMENUMODE, GUI_INMOVESIZE, GUI_POPUPMENUMODE, GUI_SYSTEMMENUMODE, HC_ACTION, HHOOK,
    KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLKHF_UP, WH_KEYBOARD_LL,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Key {
    /// Windows key pressed and released alone. Only sent, and only swallowed, when Config::win_key is on.
    WinTap,
    /// Space pressed while an Explorer window or the desktop is in front, when Config::space is on.
    /// The key is NOT swallowed unless `space_filter` returned true.
    Space,
    /// Win+E, when Config::win_e is on. Swallowed: Explorer does not open.
    WinE,
    /// Win+D while windows lie down that `show_desktop` has put there: only it can bring them back. Swallowed. Else the key is Windows' own.
    WinD,
    /// A volume key, when Config::sound is on. Swallowed, so Windows neither changes the volume nor shows its own sheet.
    /// Comes again and again while the key is held (not `Mute`).
    Volume(Volume),
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Volume { Up, Down, Mute }
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Config { pub win_key: bool, pub space: bool, pub win_e: bool, pub sound: bool }

// ---------------------------------------------------------------- the rules, without Windows

/// One keyboard event as the rules see it.
#[derive(Debug, Clone, Copy)]
struct Event {
    vk: u16,
    down: bool,
    /// Sent by a program, not by the keyboard.
    injected: bool,
    /// The key was already down before this event, so a "down" is auto-repeat.
    held: bool,
    /// For the Windows key: Ctrl, Alt or Shift is down. For a key that types: Ctrl, Alt or Windows is down.
    mods: bool,
    /// Milliseconds, wraps around.
    time: u32,
}

/// Finds a Windows key that is pressed and released with no other key pressed in between.
#[derive(Debug, Default)]
struct WinTapRule {
    /// The Windows key that is down.
    down: Option<u16>,
    /// Another key came along: this is a shortcut.
    shortcut: bool,
}
impl WinTapRule {
    /// True when this event is the release that completes a tap.
    fn on(&mut self, e: Event) -> bool {
        let is_win = e.vk == VK_LWIN.0 || e.vk == VK_RWIN.0;
        if e.injected {
            // A program typing while the Windows key is held (a remapper, a macro): a shortcut, not a tap.
            if !is_win && self.down.is_some() {
                self.shortcut = true;
            }
            return false;
        }
        match (is_win, e.down) {
            (true, true) => {
                let same = self.down == Some(e.vk);
                if self.down.is_none() || (same && !e.held) {
                    // Also starts over when an earlier release went to the lock screen (Win+L).
                    // Already held on the first event we see: we do not know what came before, so not a tap.
                    // Ctrl, Alt or Shift first (Ctrl+Win and the like): a shortcut too.
                    *self = WinTapRule { down: Some(e.vk), shortcut: e.held || e.mods };
                } else if !same {
                    self.shortcut = true; // both Windows keys together
                }
                false
            }
            (true, false) => {
                if self.down != Some(e.vk) {
                    return false;
                }
                let tap = !self.shortcut;
                *self = WinTapRule::default();
                tap
            }
            (false, true) => {
                self.shortcut = true;
                false
            }
            (false, false) => false,
        }
    }
}

const VK_D: u16 = 0x44;
const VK_E: u16 = 0x45;

/// Win and this letter with nothing else held. Once the press is ours, its repeats and its release are too.
#[derive(Debug)]
struct WinRule { vk: u16, ours: bool }
#[derive(Debug, PartialEq)]
enum Take { Pass, Swallow, Send }
impl WinRule {
    const fn of(vk: u16) -> WinRule { WinRule { vk, ours: false } }
    /// `only_win`: a Windows key is down, and no Ctrl, Alt or Shift. `wanted`: a new press is for us.
    fn on(&mut self, e: Event, only_win: impl Fn() -> bool, wanted: impl Fn() -> bool) -> Take {
        if e.vk != self.vk || e.injected { return Take::Pass; }
        if !e.down { return if std::mem::take(&mut self.ours) { Take::Swallow } else { Take::Pass }; }
        // We swallowed the press, so Windows never says that this key is held: `ours` knows.
        if self.ours && only_win() { return Take::Swallow; }
        self.ours = !e.held && only_win() && wanted();
        if self.ours { Take::Send } else { Take::Pass }
    }
}

/// The mute key counts once, however long it is held.
#[derive(Debug, Default)]
struct MuteRule { down: Option<u32> }
impl MuteRule {
    /// Repeats come at most a second apart. After a longer gap the release was lost (the lock screen took it): a new press.
    fn repeats(&mut self, e: Event) -> bool {
        let before = std::mem::replace(&mut self.down, e.down.then_some(e.time));
        e.down && before.is_some_and(|t| e.time.wrapping_sub(t) < 1500)
    }
}

/// Which volume key this is. Keys that a driver sends count as well: many keyboards send theirs that way.
fn volume(vk: u16) -> Option<Volume> {
    match vk { 0xAD => Some(Volume::Mute), 0xAE => Some(Volume::Down), 0xAF => Some(Volume::Up), _ => None }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum SpaceVerdict {
    Pass,
    Swallow,
    SwallowAndSend,
}

/// Decides about Space. Once a press is swallowed, its repeats and its release are swallowed too.
#[derive(Debug, Default)]
struct SpaceRule {
    swallowing: bool,
    last: u32,
    /// When a letter, digit or sign was last typed.
    typed: Option<u32>,
}

/// Keys that type a character: letters, digits, the number pad and punctuation.
fn is_typing_key(vk: u16) -> bool {
    matches!(vk, 0x30..=0x39 | 0x41..=0x5A | 0x60..=0x6F | 0xBA..=0xC0 | 0xDB..=0xDF | 0xE2)
}
impl SpaceRule {
    /// `plain`: no Ctrl, Alt, Shift or Windows key is down. `filter` is only asked about a fresh, plain press.
    fn on(&mut self, e: Event, plain: impl FnOnce() -> bool, filter: impl FnOnce() -> bool) -> SpaceVerdict {
        if e.injected {
            return SpaceVerdict::Pass;
        }
        if e.vk != VK_SPACE.0 {
            if e.down && !e.mods && is_typing_key(e.vk) {
                self.typed = Some(e.time);
            }
            return SpaceVerdict::Pass;
        }
        // Repeats come at most a second apart. After a longer gap the release was lost, so this is a new press.
        let repeat = self.swallowing && e.time.wrapping_sub(self.last) < 1500;
        self.last = e.time;
        if !e.down {
            let swallowed = std::mem::take(&mut self.swallowing);
            return if swallowed { SpaceVerdict::Swallow } else { SpaceVerdict::Pass };
        }
        if repeat {
            return SpaceVerdict::Swallow;
        }
        // Typing a name to jump to a file: this space is part of the name.
        if self.typed.is_some_and(|t| e.time.wrapping_sub(t) < 1000) {
            self.typed = Some(e.time);
            self.swallowing = false;
            return SpaceVerdict::Pass;
        }
        self.swallowing = !e.held && plain() && filter();
        if self.swallowing {
            SpaceVerdict::SwallowAndSend
        } else {
            SpaceVerdict::Pass
        }
    }
}

// ---------------------------------------------------------------- the hook itself

struct State {
    cfg: Config,
    win: WinTapRule,
    space: SpaceRule,
    win_e: WinRule,
    win_d: WinRule,
    mute: MuteRule,
    filter: Box<dyn Fn() -> bool + Send + Sync>,
    keys: mpsc::Sender<Key>,
}

thread_local! {
    /// Lives on the hook thread only; Windows calls the hook there.
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Windows takes a hook away without a word when one answer took too long. So it is set anew now and then; the rules
/// keep their state, and no key can come in between, because keys only arrive while this thread waits for messages.
const RENEW_MS: u32 = 2 * 60 * 1000;

thread_local! {
    static HOOK: Cell<Option<HHOOK>> = const { Cell::new(None) };
}

fn set_hook() -> windows::core::Result<()> {
    let module = unsafe { GetModuleHandleW(None) }?;
    let new = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), Some(module.into()), 0) }?;
    if let Some(old) = HOOK.replace(Some(new)) {
        let _ = unsafe { UnhookWindowsHookEx(old) }; // fails when Windows had taken it away: that is why we are here
    }
    Ok(())
}

unsafe extern "system" fn renew(_: HWND, _: u32, _: usize, _: u32) {
    let _ = set_hook(); // on failure the old one stays
}

/// The timer that renews the hook.
struct Installed(usize);
impl Drop for Installed {
    fn drop(&mut self) {
        let _ = unsafe { KillTimer(None, self.0) };
        if let Some(hook) = HOOK.take() {
            let _ = unsafe { UnhookWindowsHookEx(hook) };
        }
        // Also drops the sender, which ends the delivery thread.
        let _ = STATE.try_with(|s| s.try_borrow_mut().map(|mut s| s.take()));
    }
}

fn is_down(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(vk.0 as i32) < 0 }
}

/// Press and release a key that means nothing. Windows then sees "Win + something" and leaves Start closed.
fn mask_win_tap() -> bool {
    let key = |flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    };
    let keys = [key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)];
    unsafe { SendInput(&keys, size_of::<INPUT>() as i32) == keys.len() as u32 }
}

/// True when the event must not reach other programs.
fn handle(k: &KBDLLHOOKSTRUCT) -> bool {
    let vk = k.vkCode as u16;
    // Windows still reports the key state from before this event.
    let held = is_down(VIRTUAL_KEY(vk));
    let is_win = vk == VK_LWIN.0 || vk == VK_RWIN.0;
    let mods = if is_win {
        [VK_SHIFT, VK_CONTROL, VK_MENU].into_iter().any(is_down)
    } else {
        is_typing_key(vk) && [VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].into_iter().any(is_down)
    };
    let injected = k.flags.contains(LLKHF_INJECTED);
    let e = Event { vk, down: !k.flags.contains(LLKHF_UP), injected, held, mods, time: k.time };

    let mut tap = None;
    let mut ours = false;
    let swallow = STATE.try_with(|cell| {
        let Ok(mut cell) = cell.try_borrow_mut() else { return false };
        let Some(s) = cell.as_mut() else { return false };
        if s.cfg.win_key && s.win.on(e) {
            tap = Some(s.keys.clone());
        }
        if s.cfg.sound {
            if let Some(v) = volume(e.vk) {
                let again = v == Volume::Mute && s.mute.repeats(e);
                // Nobody listens any more: then the key is for Windows.
                return !e.down || again || s.keys.send(Key::Volume(v)).is_ok();
            }
        }
        let only_win = || [VK_LWIN, VK_RWIN].into_iter().any(is_down) && ![VK_SHIFT, VK_CONTROL, VK_MENU].into_iter().any(is_down);
        if s.cfg.win_e {
            match s.win_e.on(e, only_win, || true) {
                Take::Pass => {}
                Take::Swallow => return true,
                Take::Send => {
                    ours = s.keys.send(Key::WinE).is_ok();
                    s.win_e.ours = ours;
                    return ours;
                }
            }
        }
        match s.win_d.on(e, only_win, crate::windows_list::has_put_down) {
            Take::Pass => {}
            Take::Swallow => return true,
            Take::Send => {
                ours = s.keys.send(Key::WinD).is_ok();
                s.win_d.ours = ours;
                return ours;
            }
        }
        if !s.cfg.space {
            return false;
        }
        let filter = &s.filter;
        let plain = || ![VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].into_iter().any(is_down);
        // A panic must not cross into Windows.
        let ask = || catch_unwind(AssertUnwindSafe(filter)).unwrap_or(false);
        match s.space.on(e, plain, ask) {
            SpaceVerdict::Pass => false,
            SpaceVerdict::Swallow => true,
            // Swallowed only when on_key really hears of it.
            SpaceVerdict::SwallowAndSend => {
                let sent = s.keys.send(Key::Space).is_ok();
                s.space.swallowing = sent;
                sent
            }
        }
    });
    if ours { let _ = mask_win_tap(); } // Windows did not see the letter: without this the Windows key alone would open Start
    if let Some(keys) = tap {
        // Masked only when on_key hears of the tap; else Start opens as usual. Outside the borrow:
        // Windows calls this hook again for the masking key.
        if keys.send(Key::WinTap).is_ok() {
            let _ = mask_win_tap();
        }
    }
    swallow.unwrap_or(false)
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && lparam.0 != 0 {
        // SAFETY: for HC_ACTION Windows passes a KBDLLHOOKSTRUCT that is valid during this call.
        let k = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if handle(k) {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Low-level keyboard hook on its own thread. Drop to remove it.
pub struct Hook { pub(crate) _stop: Box<dyn Fn() + Send + Sync> }
/// `space_filter` runs inside the hook and must be fast: return true to swallow the key and send Key::Space.
/// `on_key` runs on another thread, never inside the hook.
pub fn install(
    cfg: Config,
    space_filter: impl Fn() -> bool + Send + Sync + 'static,
    on_key: impl Fn(Key) + Send + Sync + 'static,
) -> Result<Hook, String> {
    if cfg == Config::default() {
        // Nothing to watch, so do not slow the keyboard down at all.
        return Ok(Hook { _stop: Box::new(|| {}) });
    }
    let (keys, inbox) = mpsc::channel();
    let stopped = Arc::new(AtomicBool::new(false));
    let silent = stopped.clone();
    // Ends when the hook thread drops its sender. Not joined: on_key may be the one dropping the Hook.
    std::thread::Builder::new()
        .name("mac_into_pc keys".into())
        .spawn(move || {
            for key in inbox {
                if !silent.load(Ordering::SeqCst) {
                    // One panic in on_key must not end this thread, or every later key would be lost.
                    let _ = catch_unwind(AssertUnwindSafe(|| on_key(key)));
                }
            }
        })
        .map_err(|e| format!("could not start the key thread: {e}"))?;

    let filter = Box::new(space_filter);
    let stop = pump::spawn("mac_into_pc keyboard", move || {
        // Every key press on the PC waits for this thread, so it goes first.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
        let failed = |e: windows::core::Error| format!("cannot install the keyboard hook: {e}");
        let state = State { cfg, win: WinTapRule::default(), space: SpaceRule::default(), win_e: WinRule::of(VK_E), win_d: WinRule::of(VK_D), mute: MuteRule::default(), filter, keys };
        STATE.with(|s| *s.borrow_mut() = Some(state));
        set_hook().map_err(failed)?;
        Ok(Installed(unsafe { SetTimer(None, 0, RENEW_MS, Some(renew)) }))
    })?;
    Ok(Hook {
        _stop: Box::new(move || {
            stopped.store(true, Ordering::SeqCst);
            stop();
        }),
    })
}
impl Drop for Hook { fn drop(&mut self) { (self._stop)() } }

// ---------------------------------------------------------------- is Space free to use?

const INPUT_SITE: &str = "Windows.UI.Input.InputSite.WindowClass";

fn is_file_view(class: &str) -> bool {
    matches!(class, "CabinetWClass" | "Progman" | "WorkerW")
}

/// The file list of Explorer (DirectUIHWND, or the XAML input site in newer builds) and the desktop icons
/// (SysListView32). Anything else, known or not, may take text.
fn is_file_list_class(class: &str) -> bool {
    matches!(class, "DirectUIHWND" | "SysListView32" | INPUT_SITE)
}

/// Cheap check for use inside space_filter: Explorer/desktop is in front and no text field has the focus.
pub fn explorer_ready_for_space() -> bool {
    let front = unsafe { GetForegroundWindow() };
    if front.is_invalid() || !is_file_view(&sys::class_name(front)) {
        return false;
    }
    let (_, tid) = sys::window_ids(front);
    let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    // Thread 0 would mean "whatever is in front", which may have changed by now.
    if tid == 0 || unsafe { GetGUIThreadInfo(tid, &mut info) }.is_err() {
        return false;
    }
    let busy = GUI_INMENUMODE.0 | GUI_POPUPMENUMODE.0 | GUI_SYSTEMMENUMODE.0 | GUI_INMOVESIZE.0;
    // No known focus: it may be a text field we cannot see, and eating a space there is worse than no preview.
    if info.flags.0 & busy != 0 || info.hwndFocus.is_invalid() {
        return false;
    }
    if !is_file_list_class(&sys::class_name(info.hwndFocus)) {
        return false;
    }
    // And only inside the view that shows the files: never the address bar, the search box or the ribbon.
    let mut h = info.hwndFocus;
    for _ in 0..32 {
        h = unsafe { GetAncestor(h, GA_PARENT) };
        if h.is_invalid() {
            return false;
        }
        if sys::class_name(h) == "SHELLDLL_DefView" {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    const WIN: u16 = VK_LWIN.0;
    const E: u16 = b'E' as u16;

    fn ev(vk: u16, down: bool) -> Event {
        Event { vk, down, injected: false, held: false, mods: false, time: 0 }
    }
    /// Feed the events; true for each one that completed a tap.
    fn run(rule: &mut WinTapRule, events: &[Event]) -> Vec<bool> {
        events.iter().map(|&e| rule.on(e)).collect()
    }

    #[test]
    fn win_alone_is_a_tap() {
        assert_eq!(run(&mut WinTapRule::default(), &[ev(WIN, true), ev(WIN, false)]), [false, true]);
        assert_eq!(run(&mut WinTapRule::default(), &[ev(VK_RWIN.0, true), ev(VK_RWIN.0, false)]), [false, true]);
    }

    #[test]
    fn win_e_is_a_shortcut() {
        let keys = [ev(WIN, true), ev(E, true), ev(E, false), ev(WIN, false)];
        assert_eq!(run(&mut WinTapRule::default(), &keys), [false; 4]);
        let rolled = [ev(WIN, true), ev(E, true), ev(WIN, false), ev(E, false)];
        assert_eq!(run(&mut WinTapRule::default(), &rolled), [false; 4]);
    }

    #[test]
    fn a_held_win_key_is_one_tap() {
        let again = Event { held: true, ..ev(WIN, true) };
        let up = Event { held: true, ..ev(WIN, false) };
        assert_eq!(
            run(&mut WinTapRule::default(), &[ev(WIN, true), again, again, again, up]),
            [false, false, false, false, true]
        );
        // Repeats do not make a tap out of a shortcut.
        assert_eq!(run(&mut WinTapRule::default(), &[ev(WIN, true), ev(E, true), again, up]), [false; 4]);
    }

    #[test]
    fn win_e_is_ours_from_the_press_to_the_release() {
        let mut r = WinRule::of(VK_E);
        assert_eq!(r.on(ev(VK_E, true), || false, || true), Take::Pass, "a letter");
        assert_eq!(r.on(ev(VK_E, false), || false, || true), Take::Pass);
        assert_eq!(r.on(ev(VK_E, true), || true, || true), Take::Send);
        assert_eq!(r.on(ev(VK_E, true), || true, || true), Take::Swallow, "held");
        assert_eq!(r.on(ev(VK_E, false), || false, || true), Take::Swallow, "the Windows key went first");
        assert_eq!(r.on(ev(VK_E, true), || false, || true), Take::Pass);
        assert_eq!(r.on(Event { injected: true, ..ev(VK_E, true) }, || true, || true), Take::Pass);
        assert_eq!(r.on(Event { held: true, ..ev(VK_E, true) }, || true, || true), Take::Pass, "it was a letter when it went down");
    }

    /// The desktop is shown by us: the first press brings the windows back, and nothing of it reaches Explorer, also when it is held.
    #[test]
    fn win_d_is_ours_only_while_our_windows_lie_down() {
        let mut r = WinRule::of(VK_D);
        assert_eq!([r.on(ev(VK_D, true), || true, || false), r.on(ev(VK_D, false), || true, || false)], [Take::Pass, Take::Pass], "Windows shows the desktop itself");
        assert_eq!(r.on(ev(VK_D, true), || true, || true), Take::Send);
        assert_eq!([r.on(ev(VK_D, true), || true, || false), r.on(ev(VK_D, false), || true, || false)], [Take::Swallow, Take::Swallow], "they are coming back already");
        assert_eq!(r.on(ev(VK_D, true), || false, || true), Take::Pass, "a letter, or Ctrl+Win+D");
        assert_eq!(r.on(ev(VK_E, true), || true, || true), Take::Pass);
    }

    #[test]
    fn mute_counts_once_until_it_is_let_go_or_the_release_was_lost() {
        let (mut r, at) = (MuteRule::default(), |down, time| Event { time, ..ev(0xAD, down) });
        assert_eq!([at(true, 0), at(true, 500), at(true, 533), at(false, 600), at(true, 640)].map(|e| r.repeats(e)), [false, true, true, false, false]);
        assert!(!r.repeats(at(true, 9000)), "its release went to the lock screen");
        assert!(r.repeats(at(true, 9033)));
    }

    #[test]
    fn injected_keys_cancel_a_tap() {
        let fake = |vk, down| Event { injected: true, ..ev(vk, down) };
        let v = b'V' as u16;
        let mut rule = WinTapRule::default();
        // A program typing between press and release: a shortcut.
        assert_eq!(run(&mut rule, &[ev(WIN, true), fake(v, true), fake(v, false), ev(WIN, false)]), [false; 4]);
        // A Windows key pressed by a program is not a tap, and does not disturb the next real one.
        assert_eq!(run(&mut rule, &[fake(WIN, true), fake(WIN, false)]), [false, false]);
        // Our own masking key comes after the tap is decided, so it changes nothing.
        assert_eq!(
            run(&mut rule, &[ev(WIN, true), ev(WIN, false), fake(0xE8, true), fake(0xE8, false)]),
            [false, true, false, false]
        );
        assert_eq!(run(&mut rule, &[ev(WIN, true), ev(WIN, false)]), [false, true]);
    }

    #[test]
    fn a_modifier_held_before_win_makes_a_shortcut() {
        let with_ctrl = Event { mods: true, ..ev(WIN, true) };
        assert_eq!(run(&mut WinTapRule::default(), &[with_ctrl, ev(WIN, false)]), [false, false]);
        // A modifier pressed after Win is an ordinary key in between.
        let ctrl = VK_CONTROL.0;
        let keys = [ev(WIN, true), ev(ctrl, true), ev(ctrl, false), ev(WIN, false)];
        assert_eq!(run(&mut WinTapRule::default(), &keys), [false; 4]);
    }

    #[test]
    fn a_shortcut_is_not_typing() {
        let mut rule = SpaceRule::default();
        let copy = Event { mods: true, time: 100, ..ev(b'C' as u16, true) };
        assert_eq!(rule.on(copy, || true, || true), SpaceVerdict::Pass);
        assert_eq!(rule.on(Event { time: 400, ..ev(VK_SPACE.0, true) }, || true, || true), SpaceVerdict::SwallowAndSend);
    }

    #[test]
    fn space_while_typing_a_name_passes() {
        use SpaceVerdict::*;
        let yes = || true;
        let mut rule = SpaceRule::default();
        let key = |vk: u16, time| Event { time, ..ev(vk, true) };
        assert_eq!(rule.on(key(b'M' as u16, 0), yes, yes), Pass);
        assert_eq!(rule.on(space(true, 300), yes, yes), Pass);
        assert_eq!(rule.on(space(false, 350), yes, yes), Pass);
        // A second space soon after still belongs to the name.
        assert_eq!(rule.on(space(true, 1200), yes, yes), Pass);
        assert_eq!(rule.on(space(false, 1250), yes, yes), Pass);
        // Typing has stopped.
        assert_eq!(rule.on(space(true, 2500), yes, yes), SwallowAndSend);
        assert_eq!(rule.on(space(false, 2550), yes, yes), Swallow);
        // Shift, arrows and the like are not typing.
        assert_eq!(rule.on(key(VK_SHIFT.0, 3000), yes, yes), Pass);
        assert_eq!(rule.on(key(0x28, 3010), yes, yes), Pass);
        assert_eq!(rule.on(space(true, 3100), yes, yes), SwallowAndSend);
    }

    #[test]
    fn two_taps_are_two_taps() {
        let tap = [ev(WIN, true), ev(WIN, false)];
        let mut rule = WinTapRule::default();
        assert_eq!(run(&mut rule, &tap), [false, true]);
        assert_eq!(run(&mut rule, &tap), [false, true]);
        // And a shortcut in between does not leak into the next tap.
        run(&mut rule, &[ev(WIN, true), ev(E, true), ev(E, false), ev(WIN, false)]);
        assert_eq!(run(&mut rule, &tap), [false, true]);
    }

    #[test]
    fn a_release_lost_to_the_lock_screen_is_forgotten() {
        let mut rule = WinTapRule::default();
        run(&mut rule, &[ev(WIN, true), ev(b'L' as u16, true)]);
        assert_eq!(run(&mut rule, &[ev(WIN, true), ev(WIN, false)]), [false, true]);
    }

    #[test]
    fn odd_orders_are_no_taps() {
        // Release without a press, and both Windows keys together.
        assert_eq!(run(&mut WinTapRule::default(), &[ev(WIN, false)]), [false]);
        let both = [ev(WIN, true), ev(VK_RWIN.0, true), ev(VK_RWIN.0, false), ev(WIN, false)];
        assert_eq!(run(&mut WinTapRule::default(), &both), [false; 4]);
        // Hook installed while the key was already down.
        let late = [Event { held: true, ..ev(WIN, true) }, Event { held: true, ..ev(WIN, false) }];
        assert_eq!(run(&mut WinTapRule::default(), &late), [false; 2]);
    }

    fn space(down: bool, time: u32) -> Event {
        Event { time, ..ev(VK_SPACE.0, down) }
    }

    #[test]
    fn space_is_swallowed_only_when_the_filter_says_so() {
        use SpaceVerdict::*;
        let mut rule = SpaceRule::default();
        assert_eq!(rule.on(space(true, 0), || true, || false), Pass);
        assert_eq!(rule.on(space(false, 50), || true, || true), Pass);
        assert_eq!(rule.on(space(true, 100), || true, || true), SwallowAndSend);
        // Repeats and the release belong to the swallowed press, even if the filter would now say no.
        assert_eq!(rule.on(space(true, 600), || true, || false), Swallow);
        assert_eq!(rule.on(space(false, 650), || true, || false), Swallow);
        assert_eq!(rule.on(space(true, 700), || true, || false), Pass);
    }

    #[test]
    fn space_with_a_modifier_or_from_a_program_passes() {
        let mut rule = SpaceRule::default();
        assert_eq!(rule.on(space(true, 0), || false, || true), SpaceVerdict::Pass);
        assert_eq!(rule.on(Event { injected: true, ..space(true, 9) }, || true, || true), SpaceVerdict::Pass);
        assert_eq!(rule.on(Event { held: true, ..space(true, 9) }, || true, || true), SpaceVerdict::Pass);
        assert_eq!(rule.on(ev(E, true), || true, || true), SpaceVerdict::Pass);
    }

    #[test]
    fn a_lost_space_release_does_not_eat_the_next_press() {
        let mut rule = SpaceRule::default();
        assert_eq!(rule.on(space(true, 0), || true, || true), SpaceVerdict::SwallowAndSend);
        assert_eq!(rule.on(space(true, 9000), || true, || false), SpaceVerdict::Pass);
    }

    #[test]
    fn only_file_lists_count() {
        for class in ["DirectUIHWND", "SysListView32", INPUT_SITE] {
            assert!(is_file_list_class(class));
        }
        for class in ["Edit", "RichEdit20W", "RICHEDIT50W", "SysTreeView32", "SomethingNew", ""] {
            assert!(!is_file_list_class(class));
        }
        assert!(is_file_view("Progman") && !is_file_view("Notepad"));
    }

    // Space only, and the filter always says no: every key passes through untouched.
    #[test]
    fn the_hook_installs_and_stops_quickly() {
        let hook = install(Config { space: true, ..Config::default() }, || false, |_| {});
        assert!(hook.is_ok());
        let start = Instant::now();
        drop(hook);
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn nothing_to_watch_installs_nothing() {
        assert!(install(Config::default(), || true, |_| {}).is_ok());
        let _ = explorer_ready_for_space(); // must not panic, whatever is in front
    }
}
