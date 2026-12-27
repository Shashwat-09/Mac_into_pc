//! Small private helpers: guards that release what Windows hands out, and cheap window queries.
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::HiDpi::{
    SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetWindowThreadProcessId, IsWindow};

pub(crate) fn hwnd(raw: i64) -> HWND {
    HWND(raw as isize as *mut core::ffi::c_void)
}

pub(crate) fn raw(h: HWND) -> i64 {
    h.0 as isize as i64
}

pub(crate) fn is_window(h: HWND) -> bool {
    !h.is_invalid() && unsafe { IsWindow(Some(h)) }.as_bool()
}

pub(crate) fn class_name(h: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(h, &mut buf) }.max(0) as usize;
    String::from_utf16_lossy(&buf[..n.min(buf.len())])
}

/// Process and thread that own a window; (0, 0) when the window is gone.
pub(crate) fn window_ids(h: HWND) -> (u32, u32) {
    let mut pid = 0u32;
    let tid = unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    (pid, tid)
}

pub(crate) fn is_ours(pid: u32) -> bool {
    pid == unsafe { GetCurrentProcessId() }
}

pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Text up to the first NUL.
pub(crate) fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// Copy a string that COM allocated for us and free the original.
pub(crate) fn take_pwstr(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let text = unsafe { String::from_utf16_lossy(PCWSTR(p.0).as_wide()) };
    unsafe { CoTaskMemFree(Some(p.0 as *const core::ffi::c_void)) };
    text
}

pub(crate) struct Handle(pub(crate) HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// COM for the length of a call. When the thread already runs another COM model, that one is used and left alone.
pub(crate) struct Com {
    ours: bool,
}
impl Com {
    pub(crate) fn enter(model: COINIT) -> Com {
        Com { ours: unsafe { CoInitializeEx(None, model) }.is_ok() }
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.ours {
            unsafe { CoUninitialize() };
        }
    }
}

/// Makes this thread see physical pixels, whatever the process manifest says; puts the old setting back on drop.
pub(crate) struct PhysicalPixels(DPI_AWARENESS_CONTEXT);
impl PhysicalPixels {
    pub(crate) fn enter() -> PhysicalPixels {
        PhysicalPixels(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}
impl Drop for PhysicalPixels {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
}

pub(crate) fn primary() -> HMONITOR {
    unsafe { MonitorFromPoint(Default::default(), MONITOR_DEFAULTTOPRIMARY) }
}

pub(crate) fn monitor_of(h: HWND) -> HMONITOR {
    unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) }
}

/// (whole monitor, work area). Call inside a PhysicalPixels scope.
pub(crate) fn monitor_rects(m: HMONITOR) -> Option<(RECT, RECT)> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(m, &mut info) }.as_bool().then_some((info.rcMonitor, info.rcWork))
}
