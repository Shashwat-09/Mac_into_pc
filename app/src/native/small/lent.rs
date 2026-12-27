//! A window that is there only while it is used: made when it is wanted, and given back some seconds after it was hidden, with its thread
//! and all that was made to draw it.
use std::{sync::{atomic::{AtomicBool, AtomicU64, Ordering::SeqCst}, Mutex}, time::Duration};
use vt_draw::Sheet;
use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};

use crate::{native, state::lock};

const KEPT: Duration = Duration::from_secs(5);

/// `turn`: one higher with every use. `seen`: it is on the screen.
pub struct Lent<M> { label: &'static str, sheet: Mutex<Option<Sheet<M>>>, making: Mutex<()>, turn: AtomicU64, seen: AtomicBool }

impl<M: Send + 'static> Lent<M> {
    pub const fn new(label: &'static str) -> Lent<M> { Lent { label, sheet: Mutex::new(None), making: Mutex::new(()), turn: AtomicU64::new(0), seen: AtomicBool::new(false) } }
    /// The window, made if it is not there. Waits until it is: from a worker thread only.
    pub fn take(&self, make: impl FnOnce() -> Result<Sheet<M>, String>) -> Result<Sheet<M>, String> {
        self.turn.fetch_add(1, SeqCst);
        let _one = lock(&self.making);
        if let Some(s) = self.there() { return Ok(s); }
        let s = make()?;
        native::register(self.label, s.hwnd());
        *lock(&self.sheet) = Some(s.clone());
        Ok(s)
    }
    pub fn there(&self) -> Option<Sheet<M>> { lock(&self.sheet).clone().filter(|s| s.hwnd() != 0) }
    pub fn tell(&self, m: M) { if let Some(s) = self.there() { s.send(m); } }
    /// Above our other sheets, which are always on top too.
    pub fn show(&self) {
        let Some(s) = self.there() else { return };
        self.seen.store(true, SeqCst);
        s.show(true);
        let _ = unsafe { SetWindowPos(HWND(s.hwnd() as _), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) };
    }
    /// Out of sight at once. Given back when nobody has taken it again by then.
    pub fn hide(&'static self) {
        self.seen.store(false, SeqCst);
        let Some(s) = self.there() else { return };
        s.show(false);
        let turn = self.turn.load(SeqCst);
        crate::background::aside(move || {
            std::thread::sleep(KEPT);
            let _one = lock(&self.making); // or it might be taken at this very moment
            if self.turn.load(SeqCst) != turn || self.seen.load(SeqCst) { return; }
            let Some(s) = lock(&self.sheet).take() else { return };
            native::register(self.label, 0);
            s.close();
        });
    }
}
