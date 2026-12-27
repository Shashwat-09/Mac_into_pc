//! Text on the clipboard, for the name field.
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::{DataExchange::*, Memory::*, Ole::CF_UNICODETEXT};

struct Open;
impl Open {
    fn new(h: isize) -> Option<Open> {
        // Another program may just be reading it.
        for _ in 0..5 {
            if unsafe { OpenClipboard(Some(HWND(h as _))) }.is_ok() { return Some(Open); }
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        None
    }
}
impl Drop for Open { fn drop(&mut self) { let _ = unsafe { CloseClipboard() }; } }

pub fn read(h: isize) -> Option<String> {
    let _open = Open::new(h)?;
    unsafe {
        let m = HGLOBAL(GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?.0);
        let p = GlobalLock(m) as *const u16;
        if p.is_null() { return None; }
        let most = GlobalSize(m) / 2;
        let all = std::slice::from_raw_parts(p, most);
        let s = String::from_utf16_lossy(&all[..all.iter().position(|c| *c == 0).unwrap_or(most)]);
        let _ = GlobalUnlock(m);
        Some(s)
    }
}
pub fn write(h: isize, s: &str) {
    let text: Vec<u16> = s.encode_utf16().chain([0]).collect();
    let Some(_open) = Open::new(h) else { return };
    unsafe {
        let Ok(m) = GlobalAlloc(GMEM_MOVEABLE, text.len() * 2) else { return };
        let p = GlobalLock(m) as *mut u16;
        if p.is_null() { let _ = GlobalFree(Some(m)); return; }
        std::ptr::copy_nonoverlapping(text.as_ptr(), p, text.len());
        let _ = GlobalUnlock(m);
        // From here on it belongs to Windows, when it takes it.
        if EmptyClipboard().is_err() || SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(m.0))).is_err() { let _ = GlobalFree(Some(m)); }
    }
}
