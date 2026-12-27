//! Explorer's own "Show Desktop" (Win + D, three fingers down) minimizes every window there is: also our bars, and helper windows
//! that have no taskbar button, such as the overlay of a graphics card. Windows draws each of those as a small bar at the lower edge
//! of the screen, and there it stays. So ours do not go down at all, and those of others are brought up again at once.
use crate::{sys, windows_list};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::StationsAndDesktops::{GetThreadDesktop, SetThreadDesktop, HDESK};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetWindowLongPtrW, IsIconic, IsWindowVisible, SetWindowsHookExW, ShowWindowAsync, GWL_EXSTYLE, HCBT_MINMAX, HHOOK,
    SW_FORCEMINIMIZE, SW_MINIMIZE, SW_SHOWMINIMIZED, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, WH_CBT, WS_EX_APPWINDOW, WS_EX_LAYERED,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
};

/// Explorer has put everything down, and nothing has come up since: then only Explorer can bring it back.
static BY_EXPLORER: AtomicBool = AtomicBool::new(false);
static LOOKS: AtomicBool = AtomicBool::new(false);
thread_local! { static HERE: Cell<bool> = const { Cell::new(false) }; }

/// No taskbar button by its style: it can be put down, but nothing on the screen brings it back.
/// The same goes for what floats over everything and lets the mouse through, such as the Dynamic Island of Atlas, whatever else it says.
fn helper(h: HWND) -> bool {
    let ex = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32;
    let floats = WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0 | WS_EX_TOPMOST.0;
    ex & floats == floats || (ex & WS_EX_TOOLWINDOW.0 != 0 && ex & WS_EX_APPWINDOW.0 == 0)
}

/// On the thread of a window: from now on none of its bars and helper windows can be minimized. Once for each thread is enough.
pub fn stay_up() {
    if HERE.replace(true) { return; }
    // Windows takes the hook away together with the thread.
    if unsafe { SetWindowsHookExW(WH_CBT, Some(asked), None, GetCurrentThreadId()) }.is_err() { HERE.set(false); }
}
unsafe extern "system" fn asked(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let down = || [SW_MINIMIZE, SW_SHOWMINIMIZED, SW_SHOWMINNOACTIVE, SW_FORCEMINIMIZE].iter().any(|s| s.0 == (l.0 & 0xffff) as i32);
    if code == HCBT_MINMAX as i32 && down() && helper(HWND(w.0 as _)) {
        // Nobody but Explorer asks this of our bars, and then it asks all windows.
        BY_EXPLORER.store(true, SeqCst);
        helpers_up(Duration::from_millis(1500));
        return LRESULT(1);
    }
    unsafe { CallNextHookEx(Some(HHOOK::default()), code, w, l) }
}

/// Helper windows of other programs that lie at the lower edge as small bars come up again, without taking the keyboard.
/// Looks for so long, on a thread of its own: every program goes down in its own time.
pub fn helpers_up(long: Duration) {
    if LOOKS.swap(true, SeqCst) { return; }
    // On the desktop of the caller and no other: a test on an unseen one must not touch what the user sees.
    let desk = unsafe { GetThreadDesktop(GetCurrentThreadId()) }.map_or(0, |d| d.0 as isize);
    let made = std::thread::Builder::new().name("mac_into_pc helpers".into()).spawn(move || {
        if desk == 0 || unsafe { SetThreadDesktop(HDESK(desk as _)) }.is_err() { LOOKS.store(false, SeqCst); return; }
        let (end, mut asked) = (Instant::now() + long, Vec::<i64>::new());
        loop {
            for h in windows_list::top_level() {
                let raw = sys::raw(h);
                // Twice at the most: who wants to lie there may.
                if lies(h) && asked.iter().filter(|&&a| a == raw).count() < 2 {
                    asked.push(raw);
                    let _ = unsafe { ShowWindowAsync(h, SW_SHOWNOACTIVATE) };
                }
            }
            if Instant::now() >= end { break; }
            sleep(Duration::from_millis(40));
        }
        LOOKS.store(false, SeqCst);
    });
    if made.is_err() { LOOKS.store(false, SeqCst); }
}
fn lies(h: HWND) -> bool {
    (unsafe { IsIconic(h).as_bool() && IsWindowVisible(h).as_bool() }) && helper(h) && !sys::is_ours(sys::window_ids(h).0) && !windows_list::is_app_kind(h)
}

/// True once after Explorer has put everything down.
pub(crate) fn by_explorer() -> bool { BY_EXPLORER.swap(false, SeqCst) }
/// An app window has come up again: Explorer has forgotten what it had put down.
pub(crate) fn came_up(h: HWND) { if windows_list::is_app_kind(h) { BY_EXPLORER.store(false, SeqCst); } }

#[cfg(test)]
pub(crate) fn is_by_explorer() -> bool { BY_EXPLORER.load(SeqCst) }
