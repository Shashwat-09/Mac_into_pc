use crate::run::{lock, say, Switch};
use crate::{Battery, Hardware};
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;
use std::thread::{Builder, JoinHandle};
use std::time::{Duration, Instant};
use windows::core::{Error, Owned, Result, PCWSTR};
use windows::Win32::Foundation::{GetLastError, ERROR_NOT_ALL_ASSIGNED, FILETIME, HANDLE};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED, SE_SHUTDOWN_NAME, TOKEN_ADJUST_PRIVILEGES,
    TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::Power::{
    GetPwrCapabilities, GetSystemPowerStatus, IsPwrSuspendAllowed, SetSuspendState, SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED,
    ES_SYSTEM_REQUIRED, SYSTEM_POWER_CAPABILITIES, SYSTEM_POWER_STATUS,
};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, PostMessageW, SC_MONITORPOWER, WM_SYSCOMMAND};
use windows::Win32::System::Shutdown::{
    ExitWindowsEx, LockWorkStation, EWX_LOGOFF, EWX_POWEROFF, EWX_REBOOT, EXIT_WINDOWS_FLAGS, SHTDN_REASON_FLAG_PLANNED, SHTDN_REASON_MAJOR_OTHER,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{GetCurrentProcess, GetSystemTimes, OpenProcessToken};

const NO_BATTERY: u8 = 128;
const CHARGING: u8 = 8;

/// `charging` means the level is going up; plugged in but full (or held at a limit) is false.
pub fn battery() -> Option<Battery> {
    let mut power = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut power) }.ok()?;
    battery_from(&power)
}

fn battery_from(power: &SYSTEM_POWER_STATUS) -> Option<Battery> {
    // 255 = Windows does not know (yet).
    if power.BatteryFlag == 255 || power.BatteryFlag & NO_BATTERY != 0 || power.BatteryLifePercent > 100 { return None; }
    Some(Battery {
        percent: power.BatteryLifePercent,
        charging: power.BatteryFlag & CHARGING != 0,
        minutes_left: minutes_left(power.BatteryLifeTime),
    })
}

/// Windows says -1 when it does not know, which includes always while plugged in.
fn minutes_left(seconds: u32) -> Option<u32> { (seconds != u32::MAX).then_some(seconds / 60) }

#[derive(Clone, Copy)]
struct Sample { at: Instant, idle: u64, total: u64, cpu: u8 }

/// CPU since the previous call. The first call has nothing to compare with and gives 0.
pub fn hardware() -> Hardware {
    let mut hardware = Hardware { cpu: cpu(), ..Default::default() };
    let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut memory) }.is_ok() {
        hardware.mem_percent = memory.dwMemoryLoad.min(100) as u8;
        hardware.mem_total_gb = gigabytes(memory.ullTotalPhys);
        hardware.mem_used_gb = gigabytes(memory.ullTotalPhys.saturating_sub(memory.ullAvailPhys));
    }
    hardware
}

fn cpu() -> u8 {
    static LAST: Mutex<Option<Sample>> = Mutex::new(None);
    let mut last = lock(&LAST);
    let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_err() { return last.map_or(0, |s| s.cpu); }
    // Kernel time includes idle time.
    let (idle, total) = (ticks(idle), ticks(kernel) + ticks(user));
    let cpu = match *last {
        // Two callers right after each other: too short to measure, so keep the sample and its answer.
        Some(s) if s.at.elapsed() < Duration::from_millis(200) => return s.cpu,
        Some(s) => busy_percent(idle.saturating_sub(s.idle), total.saturating_sub(s.total)),
        None => 0,
    };
    *last = Some(Sample { at: Instant::now(), idle, total, cpu });
    cpu
}

fn ticks(time: FILETIME) -> u64 { u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime) }

fn busy_percent(idle: u64, total: u64) -> u8 {
    if total == 0 { return 0; }
    (total.saturating_sub(idle) as f64 * 100.0 / total as f64).round() as u8
}

/// GB as Windows counts them (1024^3), one decimal.
fn gigabytes(bytes: u64) -> f32 { ((bytes as f64 / (1u64 << 30) as f64 * 10.0).round() / 10.0) as f32 }

/// The request to stay awake belongs to a thread, so one thread holds it until `stop` is dropped.
struct Awake { stop: Sender<()>, thread: JoinHandle<()> }
static AWAKE: Mutex<Option<Awake>> = Mutex::new(None);

pub fn keep_awake() -> bool { lock(&AWAKE).is_some() }

pub fn set_keep_awake(on: bool) -> std::result::Result<(), String> {
    let mut awake = lock(&AWAKE);
    if on == awake.is_some() { return Ok(()); }
    if let Some(Awake { stop, thread }) = awake.take() {
        drop(stop);
        return thread.join().map_err(|_| "Keep awake stopped unexpectedly.".to_string());
    }
    let (stop, stopped) = channel::<()>();
    let (answer, answered) = channel();
    let thread = Builder::new().name("vt-keep-awake".into()).spawn(move || {
        let accepted = unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED) }.0 != 0;
        let _ = answer.send(accepted);
        if accepted {
            // Nothing is ever sent: this returns when `stop` is dropped.
            let _ = stopped.recv();
            unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
        }
    }).map_err(|_| "Mac_into_pc could not start a worker thread.".to_string())?;
    match answered.recv() {
        Ok(true) => { *awake = Some(Awake { stop, thread }); Ok(()) }
        _ => Err("Windows refused to stay awake.".into()),
    }
}

/// "lock" | "sleep" | "signout" | "restart" | "shutdown"; anything else is an Err.
/// Never forced: an app with unsaved work can stop signout, restart and shutdown.
pub fn action(what: &str) -> std::result::Result<(), String> {
    match what {
        "lock" => unsafe { LockWorkStation() }.map_err(|e| say(&e)),
        "sleep" => sleep(),
        _ => {
            let flags = exit_flags(what).ok_or("That power action is not known.")?;
            let allowed = allow_shutdown();
            // Signing out works without the privilege.
            if flags != EWX_LOGOFF { allowed.map_err(|e| say(&e))?; }
            unsafe { ExitWindowsEx(flags, SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_FLAG_PLANNED) }.map_err(|e| say(&e))
        }
    }
}

/// How this PC goes to sleep.
#[derive(Debug, PartialEq)]
enum SleepWay {
    /// Classic sleep (S3).
    Suspend,
    /// Modern Standby PCs have no S3. Turning the screen off is the documented way in: Windows then enters standby.
    ScreenOff,
}

const NO_SLEEP: &str = "This PC cannot go to sleep from here.";

fn sleep_way(suspend_allowed: bool, modern_standby: bool) -> std::result::Result<SleepWay, &'static str> {
    if suspend_allowed { Ok(SleepWay::Suspend) } else if modern_standby { Ok(SleepWay::ScreenOff) } else { Err(NO_SLEEP) }
}

fn sleep() -> std::result::Result<(), String> {
    static SUSPEND: Switch = Switch::latest();
    let mut power = SYSTEM_POWER_CAPABILITIES::default();
    let modern_standby = unsafe { GetPwrCapabilities(&mut power) } && power.AoAc;
    match sleep_way(unsafe { IsPwrSuspendAllowed() }, modern_standby)? {
        // Returns only after the PC has woken up again, so it runs on its worker thread.
        SleepWay::Suspend => SUSPEND.run(|| {
            allow_shutdown().map_err(|e| say(&e))?;
            if unsafe { SetSuspendState(false, false, false) } { Ok(()) } else { Err(say(&Error::from_thread())) }
        }),
        // To the shell window only, and posted, so no window can hold us up. 2 = display off.
        SleepWay::ScreenOff => {
            let shell = unsafe { GetShellWindow() };
            if shell.is_invalid() { return Err("The screen could not be turned off.".into()); }
            unsafe { PostMessageW(Some(shell), WM_SYSCOMMAND, WPARAM(SC_MONITORPOWER as usize), LPARAM(2)) }.map_err(|e| say(&e))
        }
    }
}

fn exit_flags(what: &str) -> Option<EXIT_WINDOWS_FLAGS> {
    match what {
        "signout" => Some(EWX_LOGOFF),
        "restart" => Some(EWX_REBOOT),
        "shutdown" => Some(EWX_POWEROFF),
        _ => None,
    }
}

fn allow_shutdown() -> Result<()> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token)?;
        let token = Owned::new(token);
        let mut privilege = LUID_AND_ATTRIBUTES { Attributes: SE_PRIVILEGE_ENABLED, ..Default::default() };
        LookupPrivilegeValueW(PCWSTR::null(), SE_SHUTDOWN_NAME, &mut privilege.Luid)?;
        let wanted = TOKEN_PRIVILEGES { PrivilegeCount: 1, Privileges: [privilege] };
        AdjustTokenPrivileges(*token, false, Some(&wanted), 0, None, None)?;
        // The call also succeeds when it changed nothing; the reason is in the last error.
        if GetLastError() == ERROR_NOT_ALL_ASSIGNED { return Err(ERROR_NOT_ALL_ASSIGNED.into()); }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Shutdown::{EWX_FORCE, EWX_FORCEIFHUNG};

    #[test]
    fn minutes_from_seconds() {
        assert_eq!([0, 59, 60, 5400, u32::MAX].map(minutes_left), [Some(0), Some(0), Some(1), Some(90), None]);
    }

    #[test]
    fn battery_states() {
        let power = |flag, percent, seconds| SYSTEM_POWER_STATUS { BatteryFlag: flag, BatteryLifePercent: percent, BatteryLifeTime: seconds, ..Default::default() };
        assert_eq!(battery_from(&power(1, 80, 7200)), Some(Battery { percent: 80, charging: false, minutes_left: Some(120) }));
        assert_eq!(battery_from(&power(9, 80, u32::MAX)), Some(Battery { percent: 80, charging: true, minutes_left: None }));
        assert_eq!(battery_from(&power(128, 255, u32::MAX)), None);
        assert_eq!(battery_from(&power(255, 255, u32::MAX)), None);
    }

    #[test]
    fn memory_is_rounded_to_one_decimal() {
        assert_eq!([0, 1 << 30, 16_890_000_000, 8_321_499_136].map(gigabytes), [0.0, 1.0, 15.7, 7.8]);
    }

    #[test]
    fn busy_share() {
        assert_eq!([busy_percent(0, 0), busy_percent(75, 100), busy_percent(0, 100), busy_percent(200, 100)], [0, 25, 100, 0]);
    }

    /// Checks the flags only; nothing here signs out, restarts or shuts down.
    #[test]
    fn exit_is_never_forced() {
        for what in ["signout", "restart", "shutdown"] {
            let flags = exit_flags(what);
            assert!(flags.is_some_and(|f| f.0 & (EWX_FORCE.0 | EWX_FORCEIFHUNG.0) == 0), "{what}");
        }
    }

    /// Only the choice; nothing here makes the PC sleep.
    #[test]
    fn sleep_is_chosen_by_what_the_pc_supports() {
        assert_eq!(sleep_way(true, false), Ok(SleepWay::Suspend));
        assert_eq!(sleep_way(true, true), Ok(SleepWay::Suspend));
        assert_eq!(sleep_way(false, true), Ok(SleepWay::ScreenOff));
        assert_eq!(sleep_way(false, false), Err(NO_SLEEP));
        assert!(NO_SLEEP.chars().count() <= 90);
    }

    #[test]
    fn unknown_action_is_refused() {
        for word in ["bogus", "", "Shutdown", "shutdown "] { assert!(exit_flags(word).is_none(), "{word:?}"); }
        assert_eq!(action("bogus"), Err("That power action is not known.".to_string()));
    }

    #[test]
    fn keep_awake_on_and_off() {
        assert!(!keep_awake());
        assert_eq!(set_keep_awake(true), Ok(()));
        assert_eq!(set_keep_awake(true), Ok(()));
        assert!(keep_awake());
        assert_eq!(set_keep_awake(false), Ok(()));
        assert_eq!(set_keep_awake(false), Ok(()));
        assert!(!keep_awake());
    }
}
