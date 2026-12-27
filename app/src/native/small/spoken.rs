//! What a page says in an element with role="status": a screen reader speaks it. The library for it is only loaded when one is running.
use std::{ffi::c_void, mem::transmute};
use windows::core::{implement, s, w, Interface, BSTR, HRESULT, PCSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, FARPROC};
use windows::Win32::System::{LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32}, Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE}, Variant::VARIANT};
use windows::Win32::UI::{Accessibility::*, WindowsAndMessaging::{SystemParametersInfoW, SPI_GETSCREENREADER}};

fn find(name: PCSTR) -> FARPROC {
    let dll = unsafe { LoadLibraryExW(w!("uiautomationcore.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }.ok()?;
    unsafe { GetProcAddress(dll, name) }
}
/// Narrator does not set the sign that the others set, but holds this mutex.
fn listens() -> bool {
    let mut on = windows::core::BOOL(0);
    let _ = unsafe { SystemParametersInfoW(SPI_GETSCREENREADER, 0, Some((&raw mut on).cast()), Default::default()) };
    on.as_bool() || unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, w!("NarratorRunning")).map(|h| { let _ = CloseHandle(h); }) }.is_ok()
}

/// The least that Windows wants of somebody who has something to say.
#[implement(IRawElementProviderSimple)]
struct Speaker(HWND);
impl IRawElementProviderSimple_Impl for Speaker_Impl {
    fn ProviderOptions(&self) -> windows::core::Result<ProviderOptions> { Ok(ProviderOptions_ServerSideProvider) }
    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> windows::core::Result<windows::core::IUnknown> { Err(windows::core::Error::empty()) }
    fn GetPropertyValue(&self, _: UIA_PROPERTY_ID) -> windows::core::Result<VARIANT> { Ok(VARIANT::default()) }
    fn HostRawElementProvider(&self) -> windows::core::Result<IRawElementProviderSimple> {
        let f = find(s!("UiaHostProviderFromHwnd")).ok_or_else(windows::core::Error::empty)?;
        let mut out = std::ptr::null_mut();
        unsafe {
            transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn(HWND, *mut *mut c_void) -> HRESULT>(f)(self.0, &mut out).ok()?;
            Ok(IRawElementProviderSimple::from_raw(out))
        }
    }
}

/// On the thread of the window. Only the newest counts: what is still being said about the last change is cut off.
pub fn say(hwnd: isize, what: &str) {
    if hwnd == 0 || what.is_empty() || !listens() { return; }
    let Some(f) = find(s!("UiaRaiseNotificationEvent")) else { return };
    let me: IRawElementProviderSimple = Speaker(HWND(hwnd as _)).into();
    let (text, id) = (BSTR::from(what), BSTR::from("mac_into_pc"));
    type Raise = unsafe extern "system" fn(*mut c_void, NotificationKind, NotificationProcessing, *const u16, *const u16) -> HRESULT;
    let _ = unsafe { transmute::<unsafe extern "system" fn() -> isize, Raise>(f)(me.as_raw(), NotificationKind_Other, NotificationProcessing_ImportantMostRecent, text.as_ptr(), id.as_ptr()) };
}

#[cfg(test)]
#[path = "reading.rs"]
pub mod reading;
