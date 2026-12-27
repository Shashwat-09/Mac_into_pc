//! Do Not Disturb of Windows. There is no public way to it. The state in force, also when Windows switched it on by itself, is read from the
//! kernel, where Windows keeps it for its own parts: that takes a microsecond and changes nothing. Switching goes through the object that the
//! settings of Windows use; it lives in another process and may hang, so that is done aside and has a time limit.
use crate::{background::aside, commands::run, state::AppState};
use std::{ffi::c_void, sync::{atomic::{AtomicBool, AtomicU8, Ordering::SeqCst}, mpsc::sync_channel, OnceLock}, time::{Duration, Instant}};
use tauri::{AppHandle, Emitter, Manager};
use windows::core::{interface, s, w, IUnknown, IUnknown_Vtbl, GUID, HRESULT, PCSTR, PCWSTR, PWSTR};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

const REFUSED: &str = "Windows did not switch Do Not Disturb.";
const UNKNOWN: &str = "Windows does not say whether Do Not Disturb is on.";
/// So long the object may take for one answer, and so long Windows may need until the new state is in force.
const LIMIT: Duration = Duration::from_secs(4);
const TAKES: Duration = Duration::from_millis(1500);

// ---------- the state in force ----------
/// WNF_SHEL_QUIETHOURS_ACTIVE_PROFILE_CHANGED. Four bytes: 0 off, 1 priority only, 2 alarms only.
const STATE: u64 = 0x0D83_063E_A3BF_1C75;
fn of_ntdll(name: PCSTR) -> Option<unsafe extern "system" fn() -> isize> { unsafe { GetProcAddress(GetModuleHandleW(w!("ntdll.dll")).ok()?, name) } }

/// None: this Windows does not say it.
fn in_force() -> Option<u32> {
    type Query = unsafe extern "system" fn(name: *const u64, kind: *const GUID, scope: *const c_void, stamp: *mut u32, out: *mut c_void, size: *mut u32) -> i32;
    static ASK: OnceLock<Option<Query>> = OnceLock::new();
    let ask = (*ASK.get_or_init(|| of_ntdll(s!("NtQueryWnfStateData")).map(|f| unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, Query>(f) })))?;
    let (mut stamp, mut state, mut size) = (0u32, 0u32, 4u32);
    // An empty one was never set since the start of Windows: off.
    let ok = unsafe { ask(&STATE, std::ptr::null(), std::ptr::null(), &mut stamp, (&raw mut state).cast(), &mut size) } >= 0;
    (ok && (size == 0 || size == 4)).then_some(if size == 0 { 0 } else { state })
}
/// For everybody in Mac_into_pc, on any thread: is Do Not Disturb on, by whomever? None: Windows does not say it.
pub fn on() -> Option<bool> {
    #[cfg(test)]
    if let Some(as_if) = tests::AS_IF.with(|a| a.get()) { return as_if; }
    in_force().map(|s| s != 0)
}

// ---------- the switch ----------
#[interface("6bff4732-81ec-4ffb-ae67-b6c1bc29631f")]
unsafe trait IQuietHoursSettings: IUnknown {
    fn chosen(&self, profile: *mut PWSTR) -> HRESULT;
    fn choose(&self, profile: PCWSTR) -> HRESULT;
}
const SETTINGS: GUID = GUID::from_u128(0xf53321fa_34f8_4b7f_b9a3_361877cb94cf);
const OFF: PCWSTR = w!("Microsoft.QuietHoursProfile.Unrestricted");
const ON: PCWSTR = w!("Microsoft.QuietHoursProfile.PriorityOnly");

/// Only on a thread of its own: it waits for another process.
fn object<T>(f: impl FnOnce(&IQuietHoursSettings) -> windows::core::Result<T>) -> windows::core::Result<T> {
    struct Com;
    impl Drop for Com { fn drop(&mut self) { unsafe { CoUninitialize() } } }
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
    let _com = Com;
    let s: IQuietHoursSettings = unsafe { CoCreateInstance(&SETTINGS, None, CLSCTX_LOCAL_SERVER) }?;
    f(&s)
}
/// What the user has chosen: another thing than what is in force while Windows has switched it on by itself.
fn chosen() -> windows::core::Result<bool> {
    object(|s| unsafe {
        let mut p = PWSTR::null();
        s.chosen(&mut p).ok()?;
        let on = !p.is_null() && p.as_wide() != OFF.as_wide();
        CoTaskMemFree(Some(p.0.cast()));
        Ok(on)
    })
}
fn choose(on: bool) -> windows::core::Result<()> { object(|s| unsafe { s.choose(if on { ON } else { OFF }) }.ok()) }

/// `f` aside, and what it says when it says it in time. One that hangs keeps its thread; until it comes back nobody else is sent after it.
fn limited<T: Send + 'static>(busy: &'static AtomicBool, limit: Duration, f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    struct Free(&'static AtomicBool);
    impl Drop for Free { fn drop(&mut self) { self.0.store(false, SeqCst); } }
    if busy.swap(true, SeqCst) { return None; }
    let (free, (tx, rx)) = (Free(busy), sync_channel(1));
    aside(move || { let said = f(); drop(free); let _ = tx.send(said); });
    rx.recv_timeout(limit).ok()
}
static BUSY: AtomicBool = AtomicBool::new(false);

fn get() -> Result<bool, String> {
    on().or_else(|| limited(&BUSY, LIMIT, chosen)?.ok()).ok_or_else(|| UNKNOWN.into())
}
/// `now`: the state in force. True when it is as it was asked for.
fn set(want: bool, now: impl Fn() -> Option<bool>, choose: impl FnOnce(bool) -> bool) -> Result<bool, String> {
    if now() == Some(want) { return Ok(want); }
    if !choose(want) { return Err(REFUSED.into()); }
    let from = Instant::now();
    loop {
        match now() {
            None => return Ok(want), // nobody says otherwise
            Some(is) if is == want => return Ok(want),
            // Windows itself holds it on, for a game or a talk: then "off" is only for afterwards.
            Some(_) if from.elapsed() >= TAKES => return Err(REFUSED.into()),
            Some(_) => std::thread::sleep(Duration::from_millis(30)),
        }
    }
}

// ---------- commands and the event ----------
#[tauri::command]
pub async fn dnd_get() -> Result<bool, String> { run(get).await }

#[tauri::command]
pub async fn dnd_set(app: AppHandle, on: bool) -> Result<bool, String> {
    run(move || {
        if app.state::<AppState>().safe { return Err("This is a safe run: nothing on this PC is changed.".into()); }
        let done = set(on, self::on, |on| matches!(limited(&BUSY, LIMIT, move || choose(on)), Some(Ok(()))));
        look(&app);
        done
    }).await
}

/// What all have been told: 0 off, 1 on, 2 nothing yet.
static TOLD: AtomicU8 = AtomicU8::new(2);
/// "dnd-changed" when it is another state than before, whoever did it. Called with every reading of the status, every 2 s: listening for it at
/// Windows would keep a thread, and one reading takes less than a microsecond.
pub fn look(app: &AppHandle) {
    let Some(now) = on() else { return };
    if TOLD.swap(now.into(), SeqCst) != u8::from(now) { let _ = app.emit("dnd-changed", now); }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::Cell;
    // For this thread: what `on` says, instead of Windows.
    thread_local! { pub static AS_IF: Cell<Option<Option<bool>>> = const { Cell::new(None) }; }

    #[test]
    fn it_is_read_and_the_object_of_windows_answers() {
        println!("in force: {:?}, chosen: {:?}, told: {:?}", in_force(), limited(&BUSY, LIMIT, chosen), get());
        assert!(in_force().is_some_and(|s| s <= 2));
        assert_eq!(get(), Ok(in_force() != Some(0)));
        assert!(matches!(limited(&BUSY, LIMIT, chosen), Some(Ok(_))));
        let from = Instant::now();
        for _ in 0..1000 { on(); }
        println!("1000 readings: {:?}", from.elapsed());
    }

    #[test]
    fn an_object_that_hangs_costs_only_the_time_limit() {
        static HELD: AtomicBool = AtomicBool::new(false);
        let (go, wait) = sync_channel::<()>(1);
        let from = Instant::now();
        assert_eq!(limited(&HELD, Duration::from_millis(120), move || { let _ = wait.recv(); 1 }), None);
        assert!(from.elapsed() < Duration::from_millis(1000), "{:?}", from.elapsed());
        // Nobody is sent after it, and nobody waits.
        let from = Instant::now();
        assert_eq!(limited(&HELD, Duration::from_secs(9), || 2), None);
        assert!(from.elapsed() < Duration::from_millis(50));
        go.send(()).unwrap();
        for _ in 0..200 { if !HELD.load(SeqCst) { break; } std::thread::sleep(Duration::from_millis(5)); }
        assert_eq!(limited(&HELD, Duration::from_secs(9), || 3), Some(3), "it has come back");
        assert_eq!(limited::<u8>(&HELD, Duration::from_secs(9), || panic!("a test")), None);
        assert_eq!(limited(&HELD, Duration::from_secs(9), || 4), Some(4), "a panic costs one answer");
    }

    #[test]
    fn it_counts_as_switched_only_when_it_is_in_force() {
        let state = Cell::new(Some(false));
        let mut asked = 0;
        assert_eq!(set(true, || state.get(), |on| { state.set(Some(on)); true }), Ok(true));
        assert_eq!(set(true, || state.get(), |_| { asked += 1; true }), Ok(true));
        assert_eq!(asked, 0, "it is on already");
        assert_eq!(set(false, || state.get(), |_| false), Err(REFUSED.to_string()), "the object hangs or says no");
        assert_eq!(set(false, || state.get(), |_| true), Err(REFUSED.to_string()), "Windows holds it on by itself");
        assert_eq!(set(false, || None, |_| true), Ok(false), "a Windows that does not say it");
        assert!(REFUSED.chars().count() < 90 && UNKNOWN.chars().count() < 90);
    }

    /// Switches Do Not Disturb of this PC for a moment, and back to what it was. Only by hand.
    #[test]
    #[ignore = "it changes a setting of Windows"]
    fn really_switches_dnd() {
        let Some(Ok(was)) = limited(&BUSY, LIMIT, chosen) else { panic!("the object does not answer") };
        struct Back(bool);
        impl Drop for Back { fn drop(&mut self) { let was = self.0; println!("back to {was}: {:?}", std::thread::spawn(move || choose(was)).join()); } }
        let back = Back(was);
        let switch = |on: bool| set(on, super::on, |on| matches!(limited(&BUSY, LIMIT, move || choose(on)), Some(Ok(()))));
        for on in [!was, was, !was] {
            let from = Instant::now();
            assert_eq!(switch(on), Ok(on));
            println!("{on} after {:?}: in force {:?}, chosen {:?}", from.elapsed(), in_force(), limited(&BUSY, LIMIT, chosen));
            // It is in force at once; the object itself may say the old thing for a moment.
            assert!((0..20).any(|n| { if n > 0 { std::thread::sleep(Duration::from_millis(25)); } matches!(limited(&BUSY, LIMIT, chosen), Some(Ok(c)) if c == on) }));
            assert_eq!(get(), Ok(on));
        }
        drop(back);
        assert!((0..20).any(|n| { if n > 0 { std::thread::sleep(Duration::from_millis(25)); } matches!(limited(&BUSY, LIMIT, chosen), Some(Ok(c)) if c == was) }), "as it was");
    }
}
