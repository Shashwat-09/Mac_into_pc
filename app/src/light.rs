//! What Mac_into_pc keeps only to be fast goes back to Windows when it comes to rest: a while after the start, and when the last page has gone.
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};

use tauri::{AppHandle, Manager};
use windows::Win32::System::Memory::{GetProcessHeap, HeapCompact, HeapOptimizeResources, HeapSetInformation, HEAP_FLAGS};

use crate::{icons, state::AppState};

/// There is something to give back.
static DUE: AtomicBool = AtomicBool::new(true);
/// Looks since the start. The first minute belongs to the start itself.
static LOOKS: AtomicU32 = AtomicU32::new(0);
const FIRST: u32 = 4;

/// The last page has gone, and with it all who asked for its pictures.
pub fn soon() { DUE.store(true, SeqCst); }

/// Every 15 seconds, from the thread that also looks after the browser.
pub fn look(app: &AppHandle) {
    let n = LOOKS.fetch_add(1, SeqCst);
    if n < FIRST || !app.webview_windows().is_empty() || !DUE.swap(false, SeqCst) { return; }
    icons::rest(app);
    app.state::<AppState>().pictures.clear();
    give_back();
}

/// Windows puts the free parts of all heaps together and takes back whole pages.
fn give_back() {
    #[repr(C)]
    struct How { version: u32, flags: u32 }
    let how = How { version: 1, flags: 0 };
    unsafe {
        let _ = HeapSetInformation(None, HeapOptimizeResources, Some((&raw const how).cast()), size_of::<How>());
        if let Ok(h) = GetProcessHeap() { HeapCompact(h, HEAP_FLAGS(0)); }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn what_is_in_use_stays_as_it_is() {
        let all: Vec<Vec<u8>> = (0..200u32).map(|i| vec![i as u8; 70_000]).collect();
        let kept: Vec<Vec<u8>> = all.into_iter().step_by(7).collect();
        super::give_back();
        for (n, v) in kept.iter().enumerate() { assert!(v.len() == 70_000 && v.iter().all(|b| *b == (n * 7) as u8)); }
    }
}
