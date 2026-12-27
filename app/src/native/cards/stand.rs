//! Where the windows of the cards stand among the others: right above the window of the desktop, which owns them, and under all programs.
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;

fn owner(h: HWND) -> Option<HWND> { unsafe { GetWindow(h, GW_OWNER) }.ok().filter(|o| !o.is_invalid()) }
fn above(h: HWND) -> Option<HWND> { unsafe { GetWindow(h, GW_HWNDPREV) }.ok().filter(|o| !o.is_invalid()) }
fn topmost(h: HWND) -> bool { let ex = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) }; ex as u32 & WS_EX_TOPMOST.0 != 0 }

/// Lays a card right above the desktop; `first`: also above the other cards. The desktop is its owner, so it always stays above it and comes
/// along when Win+D lifts the desktop. Nothing becomes active.
pub fn lay(card: isize, desk: HWND, first: bool) {
    let h = HWND(card as _);
    unsafe {
        if owner(h) != Some(desk) { SetWindowLongPtrW(h, GWLP_HWNDPARENT, desk.0 as isize); }
        // Past the cards that lie there already. The order may change while we walk along it: never for ever.
        let mut next = above(desk);
        for _ in 0..200 {
            match next { Some(o) if o == h && !first => return, Some(o) if o == h || owner(o) == Some(desk) => next = above(o), _ => break }
        }
        // Behind one that is always on top ours would become so too: then nothing else is there, and the top of the others is right.
        let after = next.filter(|o| !topmost(*o)).unwrap_or(HWND_TOP);
        let _ = SetWindowPos(h, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    }
}
/// For WM_WINDOWPOSCHANGING of a card: only we and its owner change its place in the order, and both say that nothing becomes active.
pub fn keep(l: isize) {
    if l == 0 { return; }
    let p = unsafe { &mut *(l as *mut WINDOWPOS) };
    // `ShowWindow` would put it before all others, over the programs: it comes where it was laid.
    if p.flags.contains(SWP_SHOWWINDOW) { p.flags |= SWP_NOZORDER; }
    if !p.flags.contains(SWP_NOZORDER) && !p.flags.contains(SWP_NOACTIVATE) { p.flags |= SWP_NOZORDER | SWP_NOACTIVATE; }
}
