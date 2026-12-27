//! Private plumbing: COM set-up, waiting with a hard limit, slow reads and switches on their own threads.
//! The promise kept here: a hung Windows service never blocks a caller longer than its limit and never piles up work.
use std::collections::VecDeque;
use std::io::Write;
use std::marker::PhantomData;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, SendError, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Once, PoisonError};
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::System::Com::{CoIncrementMTAUsage, CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

/// The longest any public function waits for Windows.
pub(crate) const LIMIT: Duration = Duration::from_millis(300);
/// How long a switch (radio, brightness, player) may wait for Windows on its worker thread.
pub(crate) const PATIENCE: Duration = Duration::from_secs(10);
pub(crate) const NOT_RESPONDING: &str = "Windows is not responding. Restart Mac_into_pc if this stays.";

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A Windows error as a plain sentence of at most 90 characters.
pub(crate) fn say(e: &windows::core::Error) -> String {
    let message = e.message();
    let text = message.trim().trim_end_matches('.');
    let mut letters = text.chars();
    match letters.next() {
        Some(first) if text.chars().count() < 90 && !text.contains('\n') => format!("{}{}.", first.to_uppercase(), letters.as_str()),
        _ => "Windows reported an error.".into(),
    }
}

/// COM is ready on this thread while this value lives. Declare it before any COM object, so it is dropped last.
pub(crate) struct Apartment { entered: bool, _this_thread_only: PhantomData<*const ()> }

pub(crate) fn apartment() -> Apartment {
    // The windows crate caches WinRT factories for the whole process. If the last COM thread ended, COM would unload
    // the DLLs behind that cache, so the process keeps one reference to the MTA on purpose and never gives it back.
    static KEEP_MTA: Once = Once::new();
    KEEP_MTA.call_once(|| { let _ = unsafe { CoIncrementMTAUsage() }; });
    // RPC_E_CHANGED_MODE: the thread already runs COM in another mode. That works too, but then it is not ours to close.
    let entered = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    Apartment { entered, _this_thread_only: PhantomData }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.entered { unsafe { CoUninitialize() } }
    }
}

/// Why a WinRT call gave no value.
#[derive(Debug)]
pub(crate) enum Miss { Late, Stuck, Failed(windows::core::Error), Gone }

impl From<windows::core::Error> for Miss {
    fn from(e: windows::core::Error) -> Self { Miss::Failed(e) }
}
impl Miss {
    pub(crate) fn text(self) -> String {
        match self {
            Miss::Late => "Windows did not answer in time.".into(),
            Miss::Stuck => NOT_RESPONDING.into(),
            Miss::Failed(e) => say(&e),
            Miss::Gone => "Windows dropped the request.".into(),
        }
    }
}

pub(crate) type Done<T> = Box<dyn FnOnce(windows::core::Result<T>) + Send>;

/// Carries a WinRT object between threads.
struct Handover<T>(T);
// SAFETY: only used here, by callers that all run on this crate's own threads inside `apartment()`. Windows completes
// such calls on MTA threads as well, so the object never leaves the apartment it was made in.
unsafe impl<T> Send for Handover<T> {}

/// Waits for a WinRT async call until `deadline`: `settle(deadline, |done| Thing::GetAsync()?.when(done))`.
/// Only for this crate's own threads, with an `apartment()` alive.
pub(crate) fn settle<T: 'static>(deadline: Instant, start: impl FnOnce(Done<T>) -> windows::core::Result<()>) -> Result<T, Miss> {
    let (tx, rx) = channel();
    start(Box::new(move |result| { let _ = tx.send(Handover(result)); }))?;
    match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        Ok(Handover(result)) => Ok(result?),
        Err(RecvTimeoutError::Timeout) => Err(Miss::Late),
        Err(RecvTimeoutError::Disconnected) => Err(Miss::Gone),
    }
}

fn spawn(work: impl FnOnce() + Send + 'static) -> Result<(), String> {
    thread::Builder::new().name("vt-system".into()).spawn(work).map(drop).map_err(|_| "Mac_into_pc could not start a worker thread.".to_string())
}

/// When a request Windows has not answered may be sent again.
#[derive(Clone, Copy)]
pub(crate) struct Timing {
    /// The first retries, `tries` of them per key; every good answer gives them back.
    pub(crate) quick: Duration,
    pub(crate) tries: u32,
    /// After that, so nothing stays dead until a restart.
    pub(crate) slow: Duration,
    /// The quick retries stop at this many unanswered requests per key. A slow one replaces the oldest in the count.
    pub(crate) max_open: usize,
    /// An answer this late is taken as lost: a click no longer waits for it.
    pub(crate) lost: Duration,
}
pub(crate) const RETRY: Timing =
    Timing { quick: Duration::from_secs(5 * 60), tries: 3, slow: Duration::from_secs(30 * 60), max_open: 4, lost: PATIENCE };

/// Requests of one kind per key (a player, "radios"), so a hung service costs one request, not one per poll.
/// While one is unanswered, a poll (`patient` = false) gets `Late` at once; a click (`patient` = true) waits for that
/// answer up to its own deadline and uses it, and asks itself when it fails. When that answer seems lost, a click uses
/// up a retry at once, and without one left it gets `Stuck` at once instead of failing unseen much later. With `keep`, a good answer is kept and
/// handed out from then on (the media session manager).
pub(crate) struct Gate<T: Clone + 'static> { timing: Timing, keep: bool, keys: Mutex<Vec<Key<T>>> }
struct Key<T> { name: String, open: Vec<Open<T>>, tries: u32, newest: u64, kept: Option<Handover<T>> }
struct Open<T> { id: u64, since: Instant, slot: Arc<Slot<T>> }
struct Slot<T> { answer: Mutex<Answer<T>>, ready: Condvar }
enum Answer<T> { Waiting, Got(Handover<windows::core::Result<T>>), Gone }

/// Goes with each request to Windows. Dropped with or without an answer, it always frees the request.
struct Reply<T: Clone + 'static> { gate: &'static Gate<T>, key: String, id: u64, slot: Arc<Slot<T>>, answer: Option<Handover<windows::core::Result<T>>> }

impl<T: Clone + 'static> Reply<T> {
    fn finish(mut self, answer: windows::core::Result<T>) { self.answer = Some(Handover(answer)); }
}

impl<T: Clone + 'static> Drop for Reply<T> {
    fn drop(&mut self) {
        let answer = self.answer.take().map(|Handover(answer)| answer);
        self.gate.answered(&self.key, self.id, answer.as_ref());
        *lock(&self.slot.answer) = match answer { Some(answer) => Answer::Got(Handover(answer)), None => Answer::Gone };
        self.slot.ready.notify_all();
    }
}

impl<T: Clone + 'static> Slot<T> {
    fn wait(&self, deadline: Instant) -> Answer<T> {
        let mut answer = lock(&self.answer);
        while matches!(*answer, Answer::Waiting) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() { break; }
            answer = self.ready.wait_timeout(answer, left).unwrap_or_else(PoisonError::into_inner).0;
        }
        match &*answer {
            Answer::Waiting => Answer::Waiting,
            Answer::Gone => Answer::Gone,
            Answer::Got(Handover(result)) => Answer::Got(Handover(result.clone())),
        }
    }
}

impl<T: Clone + 'static> Gate<T> {
    pub(crate) const fn new(timing: Timing, keep: bool) -> Self { Self { timing, keep, keys: Mutex::new(Vec::new()) } }

    pub(crate) fn ask(
        &'static self, key: &str, deadline: Instant, patient: bool, start: impl FnOnce(Done<T>) -> windows::core::Result<()>,
    ) -> Result<T, Miss> {
        let mut start = Some(start);
        loop {
            // Checked and marked under one lock.
            let (slot, mine) = {
                let mut keys = lock(&self.keys);
                let i = match keys.iter().position(|k| k.name == key) {
                    Some(i) => i,
                    None => {
                        keys.push(Key { name: key.into(), open: Vec::new(), tries: self.timing.tries, newest: 0, kept: None });
                        keys.len() - 1
                    }
                };
                let k = &mut keys[i];
                if let (true, Some(Handover(value))) = (self.keep, &k.kept) { return Ok(value.clone()); }
                let age = k.open.last().map(|newest| newest.since.elapsed());
                let lost = age.is_some_and(|age| age >= self.timing.lost);
                let may_send = age.is_none_or(|age| {
                    let quick = k.tries > 0 && k.open.len() < self.timing.max_open;
                    age >= self.timing.slow || (quick && (age >= self.timing.quick || (patient && lost)))
                });
                match start.take() {
                    Some(send) if may_send => {
                        if !k.open.is_empty() { k.tries = k.tries.saturating_sub(1); }
                        if k.open.len() >= self.timing.max_open { k.open.remove(0); }
                        k.newest += 1;
                        let (id, slot) = (k.newest, Arc::new(Slot { answer: Mutex::new(Answer::Waiting), ready: Condvar::new() }));
                        k.open.push(Open { id, since: Instant::now(), slot: slot.clone() });
                        drop(keys);
                        let reply = Reply { gate: self, key: key.into(), id, slot: slot.clone(), answer: None };
                        // If Windows drops the handler without calling it, dropping `reply` frees the request.
                        send(Box::new(move |answer| reply.finish(answer)))?;
                        (slot, true)
                    }
                    other => {
                        start = other;
                        match k.open.last() {
                            Some(_) if patient && lost => return Err(Miss::Stuck),
                            Some(newest) if patient => (newest.slot.clone(), false),
                            _ => return Err(Miss::Late),
                        }
                    }
                }
            };
            match slot.wait(deadline) {
                Answer::Got(Handover(Ok(value))) => return Ok(value),
                Answer::Waiting => return Err(Miss::Late),
                Answer::Got(Handover(Err(e))) if mine || start.is_none() => return Err(Miss::Failed(e)),
                Answer::Gone if mine || start.is_none() => return Err(Miss::Gone),
                // Somebody else's request failed: ask ourselves.
                _ => {}
            }
        }
    }

    fn answered(&self, key: &str, id: u64, answer: Option<&windows::core::Result<T>>) {
        let mut keys = lock(&self.keys);
        let Some(i) = keys.iter().position(|k| k.name == key) else { return };
        let k = &mut keys[i];
        // Windows answers again, so older requests without an answer are lost and must not hold up the next one.
        k.open.retain(|open| if answer.is_some() { open.id > id } else { open.id != id });
        if let Some(Ok(value)) = answer {
            k.tries = self.timing.tries;
            // A late answer to an older request never replaces the answer to a newer one.
            if self.keep && (id == k.newest || k.kept.is_none()) { k.kept = Some(Handover(value.clone())); }
        }
        if k.open.is_empty() && k.kept.is_none() { keys.remove(i); }
    }

    /// The kept value stopped working: ask again next time.
    pub(crate) fn forget(&self, key: &str) {
        let mut keys = lock(&self.keys);
        if let Some(i) = keys.iter().position(|k| k.name == key) {
            keys[i].kept = None;
            if keys[i].open.is_empty() { keys.remove(i); }
        }
    }
}

type Job = Box<dyn FnOnce() -> Result<(), String> + Send>;

/// Changes of one control run on ONE worker thread, one at a time, so a hung setter costs one thread.
/// `room` 1: only the newest waiting change is kept (sliders, toggles); more: changes wait in order (media keys).
/// Each caller gets the result of its own change within `wait`, or Ok when a newer change replaced it or the time
/// passed. A change that fails later is only logged: the next status shows the true value.
/// When the running change is older than `stuck`, a new change returns NOT_RESPONDING (and still waits its turn).
pub(crate) struct Switch { wait: Duration, stuck: Duration, room: usize, line: Mutex<Line>, more: Condvar, workers: AtomicUsize }
struct Line { waiting: VecDeque<(Job, Sender<Result<(), String>>)>, worker: bool, running_since: Option<Instant> }

impl Switch {
    pub(crate) const fn latest() -> Self { Self::new(LIMIT, PATIENCE, 1) }
    pub(crate) const fn queue(room: usize) -> Self { Self::new(LIMIT, PATIENCE, room) }

    pub(crate) const fn new(wait: Duration, stuck: Duration, room: usize) -> Self {
        let line = Line { waiting: VecDeque::new(), worker: false, running_since: None };
        Self { wait, stuck, room, line: Mutex::new(line), more: Condvar::new(), workers: AtomicUsize::new(0) }
    }

    pub(crate) fn run(&'static self, work: impl FnOnce() -> Result<(), String> + Send + 'static) -> Result<(), String> {
        let (reply, answer) = channel();
        let stuck = {
            let mut line = lock(&self.line);
            if self.room <= 1 {
                line.waiting.clear();
            } else if line.waiting.len() >= self.room {
                return Err("Too many changes are waiting. Try again in a moment.".into());
            }
            line.waiting.push_back((Box::new(work), reply));
            if !line.worker {
                if let Err(e) = spawn(move || self.work()) { line.waiting.clear(); return Err(e); }
                line.worker = true;
                self.workers.fetch_add(1, Ordering::SeqCst);
            }
            self.more.notify_one();
            line.running_since.is_some_and(|since| since.elapsed() > self.stuck)
        };
        if stuck { return Err(NOT_RESPONDING.into()); }
        answer.recv_timeout(self.wait).unwrap_or(Ok(()))
    }

    fn work(&'static self) {
        const IDLE: Duration = Duration::from_secs(10);
        loop {
            let (job, reply) = {
                let mut line = lock(&self.line);
                loop {
                    if let Some(next) = line.waiting.pop_front() { break next; }
                    let (again, idle) = self.more.wait_timeout(line, IDLE).unwrap_or_else(PoisonError::into_inner);
                    line = again;
                    if idle.timed_out() && line.waiting.is_empty() {
                        line.worker = false;
                        return;
                    }
                }
            };
            lock(&self.line).running_since = Some(Instant::now());
            let result = catch_unwind(AssertUnwindSafe(job)).unwrap_or_else(|_| Err("The change stopped unexpectedly.".into()));
            lock(&self.line).running_since = None;
            if let Err(SendError(Err(e))) = reply.send(result) {
                // Not eprintln!: it panics when nobody reads the error output any more, and that would end this worker.
                let _ = writeln!(std::io::stderr(), "vt-system: a change failed after its caller stopped waiting: {e}");
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn workers_started(&self) -> usize { self.workers.load(Ordering::SeqCst) }
}

/// A slow value: read on its own thread, with the last known value as the answer when the read is late.
/// At most one read runs at a time, so a hung Windows service can never pile up threads.
/// After `changed`, a read that began before the change is thrown away and a fresh one follows.
pub(crate) struct Slow<T: 'static> {
    /// None = no answer in time, keep the last known value.
    read: fn() -> Option<T>,
    state: Mutex<State<T>>,
    finished: Condvar,
}
struct State<T> { last: Option<T>, busy: bool, again: bool, started: u64, done: u64, change: u64, read_change: u64 }

impl<T: Clone + Default + Send + 'static> Slow<T> {
    pub(crate) const fn new(read: fn() -> Option<T>) -> Self {
        let state = State { last: None, busy: false, again: false, started: 0, done: 0, change: 0, read_change: 0 };
        Self { read, state: Mutex::new(state), finished: Condvar::new() }
    }

    /// Starts a read (or joins the one that is running). Give the ticket to `wait`.
    pub(crate) fn start(&'static self) -> u64 {
        let mut state = lock(&self.state);
        if !state.busy {
            state.busy = true;
            state.started += 1;
            state.read_change = state.change;
            let ticket = state.started;
            drop(state);
            if spawn(move || self.reading()).is_err() {
                let mut state = lock(&self.state);
                (state.busy, state.done) = (false, state.started);
            }
            ticket
        } else if state.read_change != state.change {
            state.again = true;
            state.started + 1
        } else {
            state.started
        }
    }

    fn reading(&'static self) {
        loop {
            let value = catch_unwind(AssertUnwindSafe(self.read)).ok().flatten();
            let mut state = lock(&self.state);
            state.done = state.started;
            if state.read_change == state.change {
                if let Some(value) = value { state.last = Some(value); }
            }
            self.finished.notify_all();
            if !std::mem::take(&mut state.again) {
                state.busy = false;
                return;
            }
            state.started += 1;
            state.read_change = state.change;
        }
    }

    pub(crate) fn wait(&'static self, ticket: u64, deadline: Instant) -> T {
        let mut state = lock(&self.state);
        while state.done < ticket {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() { break; }
            state = self.finished.wait_timeout(state, left).unwrap_or_else(PoisonError::into_inner).0;
        }
        state.last.clone().unwrap_or_default()
    }

    pub(crate) fn get(&'static self) -> T {
        let deadline = Instant::now() + LIMIT;
        self.wait(self.start(), deadline)
    }

    /// A change was made: show it at once (`patch`), and throw away reads that began before it.
    pub(crate) fn changed(&self, patch: impl FnOnce(&mut T)) {
        let mut state = lock(&self.state);
        state.change += 1;
        let mut value = state.last.take().unwrap_or_default();
        patch(&mut value);
        state.last = Some(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;
    use windows::Win32::Foundation::E_FAIL;

    const fn ms(n: u64) -> Duration { Duration::from_millis(n) }
    const FAST: Timing = Timing { quick: ms(60), tries: 2, slow: ms(200), max_open: 4, lost: ms(10_000) };
    type Kept = Mutex<Vec<Done<u32>>>;

    /// A fake WinRT call that Windows does not answer (yet): its handler is kept for the test to call later.
    fn hang(kept: &'static Kept, starts: &'static AtomicU32) -> impl FnOnce(Done<u32>) -> windows::core::Result<()> {
        move |done| { starts.fetch_add(1, Ordering::SeqCst); lock(kept).push(done); Ok(()) }
    }
    fn answer(kept: &'static Kept, i: usize, result: windows::core::Result<u32>) {
        let done = { let mut kept = lock(kept); if i < kept.len() { Some(kept.remove(i)) } else { None } };
        if let Some(done) = done { done(result); }
    }
    fn count(n: &AtomicU32) -> u32 { n.load(Ordering::SeqCst) }

    #[test]
    fn slow_value_falls_back_to_the_last_known_one() {
        static CALLS: AtomicU32 = AtomicU32::new(0);
        static VALUE: Slow<u32> = Slow::new(|| {
            let call = CALLS.fetch_add(1, Ordering::SeqCst);
            if call == 1 { thread::sleep(ms(900)); }
            Some(call + 10)
        });
        assert_eq!(VALUE.get(), 10);
        let start = Instant::now();
        assert_eq!(VALUE.get(), 10, "late read: the last known value");
        assert!(start.elapsed() < ms(500));
        assert_eq!(VALUE.get(), 10, "joins the read that is still running");
        assert_eq!(count(&CALLS), 2, "no second thread while one is busy");
        thread::sleep(ms(700));
        assert_eq!(VALUE.get(), 12);
    }

    /// A reader that never comes back costs one thread, however often it is asked.
    #[test]
    fn hung_reader_costs_one_thread() {
        static CALLS: AtomicU32 = AtomicU32::new(0);
        static VALUE: Slow<u32> = Slow::new(|| { CALLS.fetch_add(1, Ordering::SeqCst); thread::sleep(Duration::from_secs(30)); Some(1) });
        let start = Instant::now();
        for _ in 0..1000 { assert_eq!(VALUE.wait(VALUE.start(), Instant::now()), 0); }
        assert!(start.elapsed() < Duration::from_secs(5));
        let until = Instant::now() + Duration::from_secs(3);
        while count(&CALLS) == 0 && Instant::now() < until { thread::sleep(ms(5)); }
        thread::sleep(ms(100));
        assert_eq!(count(&CALLS), 1);
    }

    #[test]
    fn slow_value_survives_no_answer_and_panic() {
        static CALLS: AtomicU32 = AtomicU32::new(0);
        static VALUE: Slow<u32> = Slow::new(|| match CALLS.fetch_add(1, Ordering::SeqCst) {
            0 => Some(7),
            1 => None,
            _ => panic!("expected in this test"),
        });
        assert_eq!((VALUE.get(), VALUE.get(), VALUE.get(), VALUE.get()), (7, 7, 7, 7));
    }

    /// Point 9: a read that began before a change never comes back as the answer.
    #[test]
    fn read_from_before_a_change_is_thrown_away() {
        static SOURCE: AtomicU32 = AtomicU32::new(1);
        static READS: AtomicU32 = AtomicU32::new(0);
        static VALUE: Slow<u32> = Slow::new(|| {
            READS.fetch_add(1, Ordering::SeqCst);
            let value = SOURCE.load(Ordering::SeqCst);
            thread::sleep(ms(150));
            Some(value)
        });
        let _old = VALUE.start();
        thread::sleep(ms(50));
        SOURCE.store(2, Ordering::SeqCst);
        VALUE.changed(|v| *v = 2);
        assert_eq!(VALUE.wait(VALUE.start(), Instant::now()), 2, "the change shows at once");
        assert_eq!(VALUE.wait(VALUE.start(), Instant::now() + ms(1000)), 2, "and the fresh read agrees");
        assert_eq!(count(&READS), 2, "the old read was followed by exactly one fresh one");
    }

    /// 1,000 slider moves against a hung setter: one worker thread, and afterwards only the newest move runs.
    #[test]
    fn hung_setter_costs_one_thread() {
        static SWITCH: Switch = Switch::new(Duration::ZERO, Duration::from_secs(60), 1);
        static OPEN: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());
        static RAN: Mutex<Vec<u32>> = Mutex::new(Vec::new());
        static HUNG: AtomicU32 = AtomicU32::new(0);
        assert_eq!(SWITCH.run(|| {
            HUNG.store(1, Ordering::SeqCst);
            let mut open = lock(&OPEN.0);
            while !*open { open = OPEN.1.wait(open).unwrap_or_else(PoisonError::into_inner); }
            lock(&RAN).push(0);
            Ok(())
        }), Ok(()));
        while count(&HUNG) == 0 { thread::sleep(ms(1)); }
        for n in 1..=1000 { assert_eq!(SWITCH.run(move || { lock(&RAN).push(n); Ok(()) }), Ok(())); }
        assert_eq!(SWITCH.workers_started(), 1);
        *lock(&OPEN.0) = true;
        OPEN.1.notify_all();
        let until = Instant::now() + Duration::from_secs(3);
        while lock(&RAN).len() < 2 && Instant::now() < until { thread::sleep(ms(10)); }
        thread::sleep(ms(50));
        assert_eq!(*lock(&RAN), vec![0, 1000]);
        assert_eq!(SWITCH.workers_started(), 1);
    }

    /// Point 2: every caller gets only its own result; late failures and panics of older changes are not handed on.
    #[test]
    fn each_caller_gets_its_own_result() {
        static SWITCH: Switch = Switch::new(ms(200), Duration::from_secs(60), 1);
        assert_eq!(SWITCH.run(|| Err("Now.".into())), Err("Now.".to_string()));
        assert_eq!(SWITCH.run(|| { thread::sleep(ms(400)); Err("Broke.".into()) }), Ok(()), "still running");
        thread::sleep(ms(500));
        assert_eq!(SWITCH.run(|| Ok(())), Ok(()), "the late failure of an older change is not ours");
        assert_eq!(SWITCH.run(|| { thread::sleep(ms(400)); panic!("expected in this test") }), Ok(()));
        thread::sleep(ms(500));
        assert_eq!(SWITCH.run(|| Ok(())), Ok(()), "nor its panic");
        assert_eq!(SWITCH.run(|| panic!("expected in this test")), Err("The change stopped unexpectedly.".to_string()));
        assert_eq!(SWITCH.workers_started(), 1);
    }

    /// Point 4: a change stuck for longer than `stuck` makes new changes say so; the newest still runs afterwards.
    #[test]
    fn stuck_change_is_reported() {
        static SWITCH: Switch = Switch::new(ms(10), ms(100), 1);
        static OPEN: Mutex<bool> = Mutex::new(false);
        static RAN: Mutex<Vec<u32>> = Mutex::new(Vec::new());
        static HUNG: AtomicU32 = AtomicU32::new(0);
        assert_eq!(SWITCH.run(|| { HUNG.store(1, Ordering::SeqCst); while !*lock(&OPEN) { thread::sleep(ms(5)); } lock(&RAN).push(0); Ok(()) }), Ok(()));
        while count(&HUNG) == 0 { thread::sleep(ms(1)); }
        assert_eq!(SWITCH.run(|| { lock(&RAN).push(1); Ok(()) }), Ok(()), "not stuck yet");
        thread::sleep(ms(150));
        assert_eq!(SWITCH.run(|| { lock(&RAN).push(2); Ok(()) }), Err(NOT_RESPONDING.to_string()));
        assert!(NOT_RESPONDING.len() <= 90);
        *lock(&OPEN) = true;
        thread::sleep(ms(200));
        assert_eq!(*lock(&RAN), vec![0, 2]);
    }

    /// Point 6: media keys wait in order, up to 8.
    #[test]
    fn queued_changes_run_in_order() {
        static SWITCH: Switch = Switch::new(Duration::ZERO, Duration::from_secs(60), 8);
        static OPEN: Mutex<bool> = Mutex::new(false);
        static RAN: Mutex<Vec<u32>> = Mutex::new(Vec::new());
        static HUNG: AtomicU32 = AtomicU32::new(0);
        assert_eq!(SWITCH.run(|| { HUNG.store(1, Ordering::SeqCst); while !*lock(&OPEN) { thread::sleep(ms(5)); } lock(&RAN).push(0); Ok(()) }), Ok(()));
        while count(&HUNG) == 0 { thread::sleep(ms(1)); }
        for n in 1..=8 { assert_eq!(SWITCH.run(move || { lock(&RAN).push(n); Ok(()) }), Ok(())); }
        assert!(SWITCH.run(|| Ok(())).is_err(), "a ninth is refused");
        *lock(&OPEN) = true;
        thread::sleep(ms(200));
        assert_eq!(*lock(&RAN), (0..=8).collect::<Vec<_>>());
        assert_eq!(SWITCH.workers_started(), 1);
    }

    /// Point 1: a poll gives up at once while a request is out; a click waits for that answer and uses it, and asks
    /// itself when that request fails.
    #[test]
    fn click_waits_for_the_open_request() {
        static GATE: Gate<u32> = Gate::new(FAST, false);
        static KEPT: Kept = Mutex::new(Vec::new());
        static STARTS: AtomicU32 = AtomicU32::new(0);
        let poll = || GATE.ask("radios", Instant::now() + ms(20), false, hang(&KEPT, &STARTS));
        let click = |own: u32| thread::spawn(move || {
            GATE.ask("radios", Instant::now() + ms(2000), true, move |done| { STARTS.fetch_add(1, Ordering::SeqCst); done(Ok(own)); Ok(()) })
        });
        assert!(matches!(poll(), Err(Miss::Late)));
        let start = Instant::now();
        assert!(matches!(GATE.ask("radios", Instant::now() + ms(500), false, hang(&KEPT, &STARTS)), Err(Miss::Late)));
        assert!(start.elapsed() < ms(100), "a poll does not wait");
        let waiting = click(99);
        thread::sleep(ms(100));
        answer(&KEPT, 0, Ok(5));
        assert!(matches!(waiting.join(), Ok(Ok(5))), "the click used the answer to the open request");
        assert_eq!(count(&STARTS), 1);
        assert!(matches!(poll(), Err(Miss::Late)));
        let waiting = click(7);
        thread::sleep(ms(100));
        answer(&KEPT, 0, Err(windows::core::Error::from_hresult(E_FAIL)));
        assert!(matches!(waiting.join(), Ok(Ok(7))), "the open request failed, so the click asked itself");
        assert_eq!(count(&STARTS), 3);
    }

    /// Point 3: tries per key, given back by a good answer; then slow retries that never end.
    #[test]
    fn retries_per_key() {
        static GATE: Gate<u32> = Gate::new(FAST, false);
        static KEPT: Kept = Mutex::new(Vec::new());
        static STARTS: AtomicU32 = AtomicU32::new(0);
        let poll = |key: &'static str| { let _ = GATE.ask(key, Instant::now(), false, hang(&KEPT, &STARTS)); };
        let callers: Vec<_> = (0..8).map(|_| thread::spawn(move || poll("a"))).collect();
        for caller in callers { let _ = caller.join(); }
        assert_eq!(count(&STARTS), 1, "callers at the same time send one request");
        for (wait, expected) in [(0, 1), (80, 2), (0, 2), (80, 3), (80, 3), (150, 4), (250, 5)] {
            thread::sleep(ms(wait));
            poll("a");
            assert_eq!(count(&STARTS), expected, "after {wait} ms");
        }
        poll("b");
        assert_eq!(count(&STARTS), 6, "another key has its own tries");
        answer(&KEPT, 4, Ok(1));
        poll("a");
        assert_eq!(count(&STARTS), 7, "after an answer the lost requests no longer hold up the next one");
        thread::sleep(ms(80));
        poll("a");
        assert_eq!(count(&STARTS), 8, "a good answer gives the quick tries back");
    }

    /// Point 5: Windows drops the handler without calling it: the key is free again.
    #[test]
    fn dropped_handler_frees_the_key() {
        static GATE: Gate<u32> = Gate::new(FAST, false);
        let start = Instant::now();
        assert!(matches!(GATE.ask("a", Instant::now() + ms(1000), false, |done| { drop(done); Ok(()) }), Err(Miss::Gone)));
        assert!(start.elapsed() < ms(500));
        assert!(matches!(GATE.ask("a", Instant::now(), false, |done| { done(Ok(3)); Ok(()) }), Ok(3)));
        assert!(matches!(GATE.ask("a", Instant::now(), false, |_| Err(windows::core::Error::from_hresult(E_FAIL))), Err(Miss::Failed(_))));
        assert!(matches!(GATE.ask("a", Instant::now(), false, |done| { done(Ok(4)); Ok(()) }), Ok(4)));
    }

    /// Point 7: a kept value; a late answer is kept only from the newest request, or when nothing is kept yet.
    #[test]
    fn kept_value_comes_from_the_newest_answer() {
        static GATE: Gate<u32> = Gate::new(FAST, true);
        static KEPT: Kept = Mutex::new(Vec::new());
        static STARTS: AtomicU32 = AtomicU32::new(0);
        let poll = || GATE.ask("", Instant::now(), false, hang(&KEPT, &STARTS));
        assert!(poll().is_err());
        thread::sleep(ms(80));
        assert!(poll().is_err());
        answer(&KEPT, 1, Ok(2));
        answer(&KEPT, 0, Ok(1));
        assert!(matches!(poll(), Ok(2)), "the older, later answer did not replace the newer one");
        assert_eq!(count(&STARTS), 2);
        GATE.forget("");
        assert!(poll().is_err());
        thread::sleep(ms(80));
        assert!(poll().is_err());
        answer(&KEPT, 0, Ok(10));
        assert!(matches!(poll(), Ok(10)), "nothing was kept, so the older answer is used");
        answer(&KEPT, 0, Ok(11));
        assert!(matches!(poll(), Ok(11)), "then the newest one replaces it");
    }

    #[test]
    fn windows_errors_read_as_sentences() {
        let text = say(&windows::core::Error::from_hresult(E_FAIL));
        assert!(text.ends_with('.') && text.chars().count() <= 90 && text.starts_with(char::is_uppercase), "{text}");
        assert_eq!(Miss::Late.text(), "Windows did not answer in time.");
    }

    #[test]
    fn a_click_does_not_wait_for_a_lost_answer_and_the_slow_retry_never_ends() {
        const T: Timing = Timing { quick: ms(10_000), tries: 2, slow: ms(150), max_open: 3, lost: ms(30) };
        static GATE: Gate<u32> = Gate::new(T, false);
        static KEPT: Kept = Mutex::new(Vec::new());
        static STARTS: AtomicU32 = AtomicU32::new(0);
        let ask = |patient: bool, wait: u64| GATE.ask("radios", Instant::now() + ms(wait), patient, hang(&KEPT, &STARTS));
        assert!(matches!(ask(false, 1), Err(Miss::Late)));
        // Two clicks after a lost answer each ask anew, then there is no retry left: told at once.
        for n in 2..=3 {
            thread::sleep(ms(40));
            assert!(matches!(ask(true, 1), Err(Miss::Late)));
            assert_eq!(count(&STARTS), n);
        }
        thread::sleep(ms(40));
        let began = Instant::now();
        assert!(matches!(ask(true, 5_000), Err(Miss::Stuck)));
        assert!(began.elapsed() < ms(1_000));
        assert_eq!(count(&STARTS), 3);
        // The slow retry goes on past the ceiling, for polls too, one at a time.
        for n in 4..=8 {
            thread::sleep(ms(160));
            assert!(matches!(ask(false, 1), Err(Miss::Late)));
            assert!(matches!(ask(false, 1), Err(Miss::Late)));
            assert_eq!(count(&STARTS), n);
            assert!(lock(&GATE.keys)[0].open.len() <= T.max_open);
        }
        // The newest one is answered: everything is well again.
        answer(&KEPT, 7, Ok(5));
        thread::scope(|s| {
            s.spawn(|| { while count(&STARTS) < 9 { thread::sleep(ms(2)); } thread::sleep(ms(20)); answer(&KEPT, 7, Ok(6)); });
            assert!(matches!(ask(true, 5_000), Ok(6)));
        });
    }
}
