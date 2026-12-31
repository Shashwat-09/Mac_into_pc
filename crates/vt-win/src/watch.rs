use crate::{opened, pump, sys, windows_list};
use std::cell::RefCell;
use std::collections::HashSet;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetForegroundWindow, CHILDID_SELF, EVENT_OBJECT_CLOAKED, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE,
    EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_SHOW, EVENT_OBJECT_UNCLOAKED,
    EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MOVESIZEEND, GA_ROOT,
    OBJID_WINDOW, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WinEvent {
    /// A different window came to the front, or its title changed.
    Foreground,
    /// An app window opened, closed, was minimized or restored.
    List,
    /// The front window finished moving, resizing, maximizing or restoring.
    Geometry,
}

// ---------------------------------------------------------------- coalescing, without Windows

/// In the order of their numbers: `event as usize` is the place in here.
const KINDS: [WinEvent; 3] = [WinEvent::Foreground, WinEvent::List, WinEvent::Geometry];
const GAP: Duration = Duration::from_millis(80);

/// Lets the first event of a kind through at once, then at most one per GAP. What arrives in between is
/// folded into one event at the end of the gap, so the last change is never lost.
#[derive(Default)]
struct Coalescer {
    /// Per kind: when it was last let through, and whether one is waiting.
    slots: [(Option<Instant>, bool); 3],
}
impl Coalescer {
    /// True when the event goes out now.
    fn push(&mut self, event: WinEvent, now: Instant) -> bool {
        let slot = &mut self.slots[event as usize];
        let open = slot.0.is_none_or(|last| now.duration_since(last) >= GAP);
        *slot = if open { (Some(now), false) } else { (slot.0, true) };
        open
    }
    /// When the next waiting event is due.
    fn deadline(&self) -> Option<Instant> {
        self.slots.iter().filter(|s| s.1).filter_map(|s| s.0).min().map(|last| last + GAP)
    }
    /// Waiting events whose gap is over; they count as let through.
    fn due(&mut self, now: Instant) -> Vec<WinEvent> {
        let mut out = Vec::new();
        for kind in KINDS {
            let slot = &mut self.slots[kind as usize];
            if slot.1 && slot.0.is_none_or(|last| now.duration_since(last) >= GAP) {
                *slot = (Some(now), false);
                out.push(kind);
            }
        }
        out
    }
}

/// Runs until the sender is gone. A slow `on_event` only delays the next call: events pile up here and fold together.
fn deliver(inbox: mpsc::Receiver<WinEvent>, stopped: &AtomicBool, on_event: impl Fn(WinEvent)) {
    let mut coalescer = Coalescer::default();
    let send = |event| {
        if !stopped.load(Ordering::SeqCst) {
            // One panic in on_event must not end the delivery, or every later event would be lost.
            let _ = catch_unwind(AssertUnwindSafe(|| on_event(event)));
        }
    };
    loop {
        let next = match coalescer.deadline() {
            Some(at) => inbox.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match next {
            Ok(event) => {
                if coalescer.push(event, Instant::now()) {
                    send(event);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        for event in coalescer.due(Instant::now()) {
            send(event);
        }
    }
}

// ---------------------------------------------------------------- the Windows side

struct State {
    events: mpsc::Sender<WinEvent>,
    /// App windows seen so far. A destroyed window can no longer be asked what it was.
    known: HashSet<i64>,
    /// Those that had no title yet, so they are not in the list yet either.
    untitled: HashSet<i64>,
}
impl State {
    fn send(&self, event: WinEvent) {
        let _ = self.events.send(event);
    }
    /// True for an app window, which is remembered from then on.
    fn learn(&mut self, h: HWND) -> bool {
        let raw = sys::raw(h);
        if self.known.contains(&raw) {
            return true;
        }
        if !windows_list::is_app_kind(h) {
            return false;
        }
        self.known.insert(raw);
        if !windows_list::has_title(h) {
            self.untitled.insert(raw);
        }
        true
    }
    fn on(&mut self, event: u32, h: HWND) {
        let raw = sys::raw(h);
        match event {
            EVENT_SYSTEM_FOREGROUND => {
                if !self.known.contains(&raw) && self.learn(h) {
                    self.send(WinEvent::List);
                    opened::came(h);
                }
                opened::front();
                self.send(WinEvent::Foreground);
            }
            EVENT_OBJECT_NAMECHANGE => {
                if self.untitled.remove(&raw) {
                    self.send(WinEvent::List);
                }
                if is_front(h) {
                    self.send(WinEvent::Foreground);
                }
            }
            EVENT_OBJECT_SHOW | EVENT_OBJECT_UNCLOAKED => {
                // Most of these are buttons, menus and tooltips.
                let new = !self.known.contains(&raw);
                if unsafe { GetAncestor(h, GA_ROOT) } == h && self.learn(h) {
                    self.send(WinEvent::List);
                    if new { opened::came(h); }
                }
            }
            EVENT_OBJECT_HIDE | EVENT_OBJECT_CLOAKED => {
                if self.known.contains(&raw) {
                    self.send(WinEvent::List);
                }
            }
            EVENT_OBJECT_DESTROY => {
                self.untitled.remove(&raw);
                if self.known.remove(&raw) {
                    self.send(WinEvent::List);
                }
            }
            EVENT_SYSTEM_MINIMIZESTART | EVENT_SYSTEM_MINIMIZEEND => {
                if event == EVENT_SYSTEM_MINIMIZEEND {
                    windows_list::came_up(h);
                }
                self.send(WinEvent::List);
            }
            EVENT_SYSTEM_MOVESIZEEND => self.send(WinEvent::Geometry),
            EVENT_OBJECT_LOCATIONCHANGE if is_front(h) => self.send(WinEvent::Geometry),
            _ => {}
        }
    }
}

fn is_front(h: HWND) -> bool {
    h == unsafe { GetForegroundWindow() }
}

thread_local! {
    /// Lives on the watcher thread only; Windows delivers the events there.
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

unsafe extern "system" fn on_win_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    h: HWND,
    object: i32,
    child: i32,
    _thread: u32,
    _time: u32,
) {
    // First and cheapest: carets, the mouse pointer and list items make most of the noise.
    if object != OBJID_WINDOW.0 || child != CHILDID_SELF as i32 || h.is_invalid() {
        return;
    }
    let _ = STATE.try_with(|s| {
        if let Ok(mut s) = s.try_borrow_mut() {
            if let Some(s) = s.as_mut() {
                s.on(event, h);
            }
        }
    });
}

#[derive(Default)]
struct Hooks(Vec<HWINEVENTHOOK>);
impl Drop for Hooks {
    fn drop(&mut self) {
        for &hook in &self.0 {
            let _ = unsafe { UnhookWinEvent(hook) };
        }
        // Also drops the sender, which ends the delivery thread.
        let _ = STATE.try_with(|s| s.try_borrow_mut().map(|mut s| s.take()));
    }
}

fn hook_all(events: mpsc::Sender<WinEvent>) -> Result<Hooks, String> {
    let mut state = State { events, known: HashSet::new(), untitled: HashSet::new() };
    for h in windows_list::top_level() {
        state.learn(h);
    }
    STATE.with(|s| *s.borrow_mut() = Some(state));

    // Our own windows only matter when one of them takes the front.
    let others = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
    let ranges = [
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, WINEVENT_OUTOFCONTEXT),
        (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND, others),
        (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, others),
        (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, others), // destroy, show, hide
        (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_NAMECHANGE, others),
        (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED, others), // how Store apps appear and go away
    ];
    let mut hooks = Hooks::default();
    for (first, last, flags) in ranges {
        let hook = unsafe { SetWinEventHook(first, last, None, Some(on_win_event), 0, 0, flags) };
        if hook.is_invalid() {
            return Err(format!("cannot watch window events ({first:#x})"));
        }
        hooks.0.push(hook);
    }
    Ok(hooks)
}

/// SetWinEventHook watcher on its own thread. Events are coalesced (at most one of each kind per 80 ms). Drop to stop.
pub struct Watcher { pub(crate) _stop: Box<dyn Fn() + Send + Sync> }
pub fn start(on_event: impl Fn(WinEvent) + Send + Sync + 'static) -> Result<Watcher, String> {
    let (events, inbox) = mpsc::channel();
    let stopped = Arc::new(AtomicBool::new(false));
    let silent = stopped.clone();
    // Ends when the watcher thread drops its sender. Not joined: on_event may be the one dropping the Watcher.
    std::thread::Builder::new()
        .name("mac_into_pc events".into())
        .spawn(move || deliver(inbox, &silent, on_event))
        .map_err(|e| format!("could not start the event thread: {e}"))?;
    let stop = pump::spawn("mac_into_pc watcher", move || hook_all(events))?;
    Ok(Watcher {
        _stop: Box::new(move || {
            stopped.store(true, Ordering::SeqCst);
            stop();
        }),
    })
}
impl Drop for Watcher { fn drop(&mut self) { (self._stop)() } }

#[cfg(test)]
mod tests {
    use super::WinEvent::*;
    use super::*;
    use std::sync::Mutex;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_burst_becomes_first_and_last() {
        let t = Instant::now();
        let mut c = Coalescer::default();
        assert!(c.push(Geometry, t));
        for n in 1..8 {
            assert!(!c.push(Geometry, t + ms(n * 10)));
        }
        assert_eq!(c.deadline(), Some(t + GAP));
        assert!(c.due(t + ms(79)).is_empty());
        assert_eq!(c.due(t + ms(80)), [Geometry]);
        // Nothing is left over, and the next one has to wait again.
        assert_eq!(c.deadline(), None);
        assert!(c.due(t + ms(90)).is_empty());
        assert!(!c.push(Geometry, t + ms(100)));
        assert_eq!(c.deadline(), Some(t + ms(160)));
    }

    #[test]
    fn kinds_do_not_hold_each_other_back() {
        let t = Instant::now();
        let mut c = Coalescer::default();
        assert!(c.push(Foreground, t) && c.push(List, t) && c.push(Geometry, t));
        assert!(!c.push(List, t + ms(5)) && !c.push(Foreground, t + ms(6)));
        assert_eq!(c.due(t + ms(80)), [Foreground, List]);
    }

    #[test]
    fn slow_events_all_pass() {
        let t = Instant::now();
        let mut c = Coalescer::default();
        assert!((0..5).all(|n| c.push(List, t + ms(n * 80))));
        assert_eq!(c.deadline(), None);
    }

    #[test]
    fn delivery_keeps_the_trailing_event_and_then_ends() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let (tx, rx) = mpsc::channel();
        // All queued before the worker starts, so they arrive as one burst.
        for _ in 0..20 {
            tx.send(List).expect("receiver is alive");
        }
        let worker = std::thread::spawn(move || {
            deliver(rx, &AtomicBool::new(false), move |e| {
                if let Ok(mut log) = log.lock() {
                    log.push(e);
                }
            })
        });
        std::thread::sleep(ms(400));
        drop(tx);
        assert!(worker.join().is_ok());
        assert_eq!(*seen.lock().expect("log"), [List, List]);
    }

    #[test]
    fn a_panic_in_on_event_does_not_stop_delivery() {
        let seen = Arc::new(Mutex::new(0));
        let count = seen.clone();
        let (tx, rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            deliver(rx, &AtomicBool::new(false), move |e| {
                if let Ok(mut n) = count.lock() {
                    *n += 1;
                }
                if e == List {
                    // Not panic!(): no message in the test output.
                    std::panic::resume_unwind(Box::new("on_event failed"));
                }
            })
        });
        tx.send(List).expect("worker runs");
        tx.send(Foreground).expect("worker still runs");
        drop(tx);
        assert!(worker.join().is_ok());
        assert_eq!(*seen.lock().expect("count"), 2);
    }

    #[test]
    fn the_watcher_starts_and_stops() {
        let watcher = start(|_| {});
        assert!(watcher.is_ok());
        let begin = Instant::now();
        drop(watcher);
        assert!(begin.elapsed() < Duration::from_secs(1));
    }
}
