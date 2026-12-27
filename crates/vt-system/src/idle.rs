//! Is somebody at the PC, does something play, is the desktop ours? Only looks, never changes anything.
use windows::core::PWSTR;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Power::{CallNtPowerInformation, SystemExecutionState, ES_DISPLAY_REQUIRED};
use windows::Win32::System::RemoteDesktop::{WTSFreeMemory, WTSQuerySessionInformationW, WTSSessionInfoEx, WTSINFOEXW, WTS_CURRENT_SESSION};
use windows::Win32::System::StationsAndDesktops::{CloseDesktop, GetUserObjectInformationW, OpenInputDesktop, DESKTOP_READOBJECTS, UOI_NAME};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUERY_USER_NOTIFICATION_STATE, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow};

/// Milliseconds since Windows started, sleep included. The clock of `last_input`.
pub fn now() -> u64 { unsafe { GetTickCount64() } }

/// When the last key, click or movement was, in the time of `now`. None: Windows does not say.
pub fn last_input() -> Option<u64> {
    let mut info = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe { GetLastInputInfo(&mut info) }.as_bool().then(|| widen(now(), info.dwTime))
}

pub fn seconds() -> Option<u64> { last_input().map(|at| now().saturating_sub(at) / 1000) }

/// Windows counts input in 32 bits, which start again after 49 days. A stamp just ahead of `now` is input of this moment.
fn widen(now: u64, stamp: u32) -> u64 {
    let ago = (now as u32).wrapping_sub(stamp);
    if ago > u32::MAX - 60_000 { now } else { now.saturating_sub(u64::from(ago)) }
}

/// What wants the screen to stay as it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Plays {
    /// Some program asks Windows to keep the display on: a film, a call, "Keep awake", a film that is our own wallpaper.
    Display,
    /// A program fills a monitor.
    Covered,
    /// A presentation, or a game that has the screen to itself.
    Presentation,
}

/// `covered`: does a window fill a monitor? Windows has a word for that as well ("busy"), but it says it while only the desktop shows,
/// and leaves it out in the middle of a game, so it is not asked.
/// One answer means little: these signals come and go for single moments, on a PC that nobody uses and during a film.
pub fn playing(covered: impl FnOnce() -> bool) -> Option<Plays> {
    plays(unsafe { SHQueryUserNotificationState() }.unwrap_or_default(), covered, display_required)
}

fn plays(state: QUERY_USER_NOTIFICATION_STATE, covered: impl FnOnce() -> bool, display: impl FnOnce() -> bool) -> Option<Plays> {
    if state == QUNS_PRESENTATION_MODE || state == QUNS_RUNNING_D3D_FULL_SCREEN { return Some(Plays::Presentation); }
    if covered() { return Some(Plays::Covered); }
    display().then_some(Plays::Display)
}

fn display_required() -> bool {
    let mut state = 0u32;
    let status = unsafe { CallNtPowerInformation(SystemExecutionState, None, 0, Some((&raw mut state).cast()), size_of::<u32>() as u32) };
    status.is_ok() && state & ES_DISPLAY_REQUIRED.0 != 0
}

/// The session is locked.
pub fn locked() -> bool {
    let (mut data, mut size) = (PWSTR::null(), 0);
    if unsafe { WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, WTSSessionInfoEx, &mut data, &mut size) }.is_err() || data.is_null() { return false; }
    let info = (size as usize >= size_of::<WTSINFOEXW>()).then(|| unsafe { data.0.cast::<WTSINFOEXW>().read_unaligned() });
    unsafe { WTSFreeMemory(data.0.cast()) };
    // 0 locked, 1 not, -1 not known.
    info.is_some_and(|i| i.Level == 1 && unsafe { i.Data.WTSInfoExLevel1.SessionFlags } == 0)
}

/// Another desktop than ours gets the input: the lock screen, Ctrl+Alt+Del, UAC. We may not even open those.
pub fn other_desktop() -> bool {
    let Ok(desktop) = (unsafe { OpenInputDesktop(Default::default(), false, DESKTOP_READOBJECTS) }) else { return true };
    let mut name = [0u16; 64];
    let read = unsafe { GetUserObjectInformationW(HANDLE(desktop.0), UOI_NAME, Some(name.as_mut_ptr().cast()), size_of_val(&name) as u32, None) };
    let _ = unsafe { CloseDesktop(desktop) };
    read.is_err() || !text(&name).eq_ignore_ascii_case("Default")
}

/// UAC set to "do not dim the desktop" asks in a window among the others.
pub fn asks() -> bool {
    let mut class = [0u16; 64];
    unsafe { GetClassNameW(GetForegroundWindow(), &mut class) };
    text(&class).starts_with("$$$Secure UAP")
}

fn text(buffer: &[u16]) -> String { String::from_utf16_lossy(buffer.split(|c| *c == 0).next().unwrap_or_default()) }

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Shell::{QUNS_ACCEPTS_NOTIFICATIONS, QUNS_BUSY, QUNS_NOT_PRESENT, QUNS_QUIET_TIME};

    #[test]
    fn the_stamp_of_windows_starts_again_after_49_days() {
        assert_eq!(widen(10_000, 4_000), 4_000);
        assert_eq!(widen(10_000, 10_016), 10_000, "a moment ahead");
        let day50 = (1u64 << 32) + 5_000;
        assert_eq!(widen(day50, 2_000), (1 << 32) + 2_000);
        assert_eq!(widen(day50, u32::MAX - 999), (1 << 32) - 1_000, "input before the count began anew");
        assert_eq!(widen(3u64 << 32, 0), 3 << 32);
    }

    #[test]
    fn a_window_that_fills_a_monitor_counts_whatever_windows_says() {
        for s in [QUNS_BUSY, QUNS_ACCEPTS_NOTIFICATIONS, QUNS_NOT_PRESENT, QUNS_QUIET_TIME, Default::default()] {
            assert_eq!(plays(s, || true, || false), Some(Plays::Covered));
            assert_eq!(plays(s, || true, || true), Some(Plays::Covered));
            assert_eq!(plays(s, || false, || true), Some(Plays::Display), "a film in a window");
            assert_eq!(plays(s, || false, || false), None, "only the desktop, even when Windows says busy");
        }
        for s in [QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN] { assert_eq!(plays(s, || false, || false), Some(Plays::Presentation)); }
    }

    /// Reads the real PC; only what must be true on every one.
    #[test]
    fn the_answers_of_this_pc_make_sense() {
        let at = last_input();
        assert!(at.is_some_and(|at| at <= now()), "{at:?}");
        assert!(seconds().is_some_and(|s| s <= now() / 1000));
        assert!(!locked() || other_desktop());
        assert_ne!(playing(|| false), Some(Plays::Covered));
    }

    #[test]
    fn text_ends_at_the_first_zero() {
        assert_eq!(text(&[68, 101, 0, 70]), "De");
        assert_eq!(text(&[]), "");
    }
}
