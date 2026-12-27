use crate::sys::{self, PhysicalPixels};
use crate::taskbar::ask_explorer;
use windows::core::w;
use windows::Win32::UI::Shell::{
    ABE_BOTTOM, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW;

/// Which screen edge a bar reserves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Edge { Top, Bottom }

/// Reserve `thickness` physical pixels at `edge` of the primary monitor for window `hwnd` (SHAppBarMessage ABM_NEW/SETPOS),
/// so maximized windows do not cover it. Dropping it releases the space.
pub struct Reserved { pub(crate) hwnd: i64 }
pub fn reserve(hwnd: i64, edge: Edge, thickness: i32) -> Result<Reserved, String> {
    let window = sys::hwnd(hwnd);
    if !sys::is_window(window) {
        return Err("cannot reserve screen space: the window does not exist".into());
    }
    if thickness <= 0 {
        return Err("cannot reserve screen space: the thickness must be above zero".into());
    }
    let _px = PhysicalPixels::enter();
    let (monitor, _) = sys::monitor_rects(sys::primary()).ok_or("cannot read the primary monitor")?;

    let mut data = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: window,
        // Explorer sends its notifications with this message; 0 (failure) only means we get none.
        uCallbackMessage: unsafe { RegisterWindowMessageW(w!("MacIntoPcAppBar")) },
        ..Default::default()
    };
    // From here on every way out releases the space again, also when an answer comes too late.
    let reserved = Reserved { hwnd };
    let new = || ask(ABM_NEW, data).map(|(answer, _)| answer != 0);
    // Refused: the window still has space from before, whose release did not reach Explorer. Give that back first.
    if !new()? && !(ask(ABM_REMOVE, data).is_ok() && new()?) {
        return Err("Windows refused the screen space".into());
    }

    data.uEdge = match edge {
        Edge::Top => ABE_TOP,
        Edge::Bottom => ABE_BOTTOM,
    };
    data.rc = monitor;
    trim(&mut data, edge, thickness);
    // Explorer moves the rectangle past other bars on this edge; keep that edge and set our thickness again.
    data = ask(ABM_QUERYPOS, data)?.1;
    trim(&mut data, edge, thickness);
    if ask(ABM_SETPOS, data)?.0 == 0 {
        return Err("Windows did not set the reserved screen space".into());
    }
    Ok(reserved)
}

/// To the real taskbar only, never to another program that stands in for it, and never longer than 2 seconds.
fn ask(message: u32, data: APPBARDATA) -> Result<(usize, APPBARDATA), String> {
    ask_explorer(message, data).ok_or_else(|| "the Windows taskbar did not answer".to_string())
}

fn trim(data: &mut APPBARDATA, edge: Edge, thickness: i32) {
    match edge {
        Edge::Top => data.rc.bottom = data.rc.top + thickness,
        Edge::Bottom => data.rc.top = data.rc.bottom - thickness,
    }
}

impl Reserved { pub fn hwnd(&self) -> i64 { self.hwnd } }
impl Drop for Reserved {
    fn drop(&mut self) {
        // Not delivered: the next reserve() for this window releases it, and Explorer does when the window is gone.
        let _ = ask(ABM_REMOVE, APPBARDATA { hWnd: sys::hwnd(self.hwnd), ..Default::default() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Never reserves anything: only the checks that come before Explorer is asked.
    #[test]
    fn bad_input_is_refused() {
        assert!(reserve(0, Edge::Top, 30).is_err());
    }

    #[test]
    fn trim_keeps_the_screen_edge() {
        let mut d = APPBARDATA::default();
        d.rc.bottom = 1080;
        trim(&mut d, Edge::Bottom, 40);
        let rc = d.rc;
        assert_eq!((rc.top, rc.bottom), (1040, 1080));
        d.rc.top = 0;
        trim(&mut d, Edge::Top, 30);
        let rc = d.rc;
        assert_eq!((rc.top, rc.bottom), (0, 30));
    }
}
