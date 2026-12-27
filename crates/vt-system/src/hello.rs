//! The question of Windows "Is it you?": face, finger or PIN, in a window of Windows itself. We only hear the answer.
use std::sync::{atomic::{AtomicU32, Ordering::SeqCst}, Mutex, MutexGuard, PoisonError};
use windows::core::{factory, Result, HSTRING};
use windows::Security::Credentials::UI::{UserConsentVerificationResult as Said, UserConsentVerifier, UserConsentVerifierAvailability as Can};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::IUserConsentVerifierInterop;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reply {
    Verified,
    /// Cancelled or not recognised: the user may try again.
    Refused,
    /// Too many wrong tries, or something went wrong. It is there all the same, and may be asked again.
    GaveUp,
    /// This PC cannot ask: no device, nothing set up, or forbidden.
    Missing,
}

/// What takes away the question on the screen, and how often `cancel` was called: one that comes up after that goes at once.
type Away = Box<dyn FnOnce() + Send>;
static OPEN: Mutex<Option<Away>> = Mutex::new(None);
static CANCELS: AtomicU32 = AtomicU32::new(0);

fn open() -> MutexGuard<'static, Option<Away>> { OPEN.lock().unwrap_or_else(PoisonError::into_inner) }

/// The question for a window has the same type of answer as the one without.
fn like<T>(_: fn(&HSTRING) -> Result<T>, asked: Result<T>) -> Result<T> { asked }

/// Is there a PIN, a face or a finger that Windows knows? None: it does not say now, because the device is busy or something went
/// wrong. Shows nothing. May take a second.
pub fn available() -> Option<bool> { UserConsentVerifier::CheckAvailabilityAsync().and_then(|a| a.join()).ok().and_then(can) }

fn can(said: Can) -> Option<bool> {
    match said {
        Can::Available => Some(true),
        Can::DeviceNotPresent | Can::NotConfiguredForUser | Can::DisabledByPolicy => Some(false),
        _ => None,
    }
}

/// Asks over the window `window` and waits for the answer, however long the user takes: never on a thread that others wait for.
pub fn ask(window: i64, text: &str) -> Reply {
    let before = CANCELS.load(SeqCst);
    if available() == Some(false) { return Reply::Missing; }
    let asked = factory::<UserConsentVerifier, IUserConsentVerifierInterop>()
        .and_then(|i| like(UserConsentVerifier::RequestVerificationAsync, unsafe { i.RequestVerificationForWindowAsync(HWND(window as _), &HSTRING::from(text)) }));
    let Ok(question) = asked else { return Reply::GaveUp };
    let away = question.clone();
    *open() = Some(Box::new(move || { let _ = away.Cancel(); }));
    if CANCELS.load(SeqCst) != before { cancel(); }
    let said = question.join();
    open().take();
    said.map_or(Reply::GaveUp, reply)
}

/// Takes the question away. Whoever waits for its answer hears `GaveUp` or `Refused`.
pub fn cancel() {
    CANCELS.fetch_add(1, SeqCst);
    let away = open().take();
    if let Some(away) = away { away(); }
}

fn reply(said: Said) -> Reply {
    match said {
        Said::Verified => Reply::Verified,
        Said::Canceled | Said::DeviceBusy => Reply::Refused,
        Said::DeviceNotPresent | Said::NotConfiguredForUser | Said::DisabledByPolicy => Reply::Missing,
        _ => Reply::GaveUp,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The question itself is never asked in a test.
    #[test]
    fn only_one_answer_opens() {
        for n in -1..12 {
            let r = reply(Said(n));
            assert_eq!(r == Reply::Verified, n == 0, "{n}");
        }
        assert_eq!((reply(Said::Canceled), reply(Said::DeviceBusy)), (Reply::Refused, Reply::Refused));
        for not_there in [Said::DeviceNotPresent, Said::NotConfiguredForUser, Said::DisabledByPolicy] { assert_eq!(reply(not_there), Reply::Missing, "{not_there:?}"); }
        for ended in [Said::RetriesExhausted, Said(-1), Said(99)] { assert_eq!(reply(ended), Reply::GaveUp, "{ended:?}: Windows Hello is there"); }
    }

    #[test]
    fn a_device_that_is_busy_is_no_device_that_is_missing() {
        assert_eq!(can(Can::Available), Some(true));
        for no in [Can::DeviceNotPresent, Can::NotConfiguredForUser, Can::DisabledByPolicy] { assert_eq!(can(no), Some(false), "{no:?}"); }
        for unknown in [Can::DeviceBusy, Can(-1), Can(99)] { assert_eq!(can(unknown), None, "{unknown:?}"); }
    }

    #[test]
    fn nothing_open_is_nothing_to_cancel() {
        let before = CANCELS.load(SeqCst);
        cancel();
        assert!(open().is_none() && CANCELS.load(SeqCst) > before);
    }
}
