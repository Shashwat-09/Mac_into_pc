//! The small places of maximised windows. When a bar takes room at the top of the screen, Windows moves them down by its
//! height, and when the bar goes it moves only some of them back. After ten starts such a window would open half a screen
//! lower. So they are noted before our bar comes and put right after it has gone.
use crate::{sys, windows_list, Rect};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::UI::WindowsAndMessaging::*;

/// The place on the screen, packed.
const NOTED: PCWSTR = w!("MacIntoPcSmallPlace");
/// SetWindowPlacement notes the small place first and then does the command. No command has this number (the last one is 11),
/// so nothing else happens: SW_SHOWNA would lift the window above the others, SW_SHOWMAXIMIZED would bring it to the front.
pub(crate) const NOTHING_ELSE: u32 = 12;
/// Bars are not higher, also at a scale of 300 %.
const MOST: i32 = 200;

fn pack(r: Rect) -> usize {
    let near = |n: i32| n.clamp(i16::MIN as i32, i16::MAX as i32) as u16 as usize;
    let size = |n: i32| n.clamp(1, u16::MAX as i32) as usize;
    near(r.x) | near(r.y) << 16 | size(r.w) << 32 | size(r.h) << 48
}
fn unpack(v: usize) -> Option<Rect> {
    let part = |at: u32| (v >> at) as u16;
    (v != 0).then_some(Rect { x: part(0) as i16 as i32, y: part(16) as i16 as i32, w: part(32) as i32, h: part(48) as i32 })
}

/// How far the places that Windows tells are from those on the screen: it counts from the corner of the free room.
fn corner(h: HWND) -> (i32, i32) {
    sys::monitor_rects(sys::monitor_of(h)).map_or((0, 0), |(all, work)| (work.left - all.left, work.top - all.top))
}

/// The small place on the screen of a window that is maximised, or will be when it is opened again. And whether it is minimised.
fn small_place(h: HWND) -> Option<(Rect, bool)> {
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe { GetWindowPlacement(h, &mut p) }.ok()?;
    let (r, (x, y)) = (p.rcNormalPosition, corner(h));
    let down = p.showCmd == SW_SHOWMINIMIZED.0 as u32;
    let large = p.showCmd == SW_SHOWMAXIMIZED.0 as u32 || down && p.flags.contains(WPF_RESTORETOMAXIMIZED);
    let place = Rect { x: r.left + x, y: r.top + y, w: r.right - r.left, h: r.bottom - r.top };
    (large && place.w > 0 && place.h > 0).then_some((place, down))
}

/// Moved by a bar and by nobody else: only up or down, and not far.
fn by_a_bar(noted: Rect, now: Rect) -> bool {
    noted != now && Rect { y: noted.y, ..now } == noted && (now.y - noted.y).abs() <= MOST
}

fn put_right(h: HWND) {
    let Some(noted) = unpack(unsafe { GetPropW(h, NOTED) }.0 as usize) else { return };
    let Some((_, down)) = small_place(h).filter(|(now, _)| by_a_bar(noted, *now)) else { return };
    let (x, y) = corner(h);
    let p = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        flags: WPF_ASYNCWINDOWPLACEMENT | if down { WPF_RESTORETOMAXIMIZED } else { Default::default() }, // a hung program does not hold us
        showCmd: NOTHING_ELSE,
        rcNormalPosition: windows::Win32::Foundation::RECT { left: noted.x - x, top: noted.y - y, right: noted.x - x + noted.w, bottom: noted.y - y + noted.h },
        ..Default::default()
    };
    let _ = unsafe { SetWindowPlacement(h, &p) };
}

fn note_all(all: &[HWND]) {
    for &h in all {
        put_right(h); // a run that ended badly
        if let Some((place, _)) = small_place(h) {
            let _ = unsafe { SetPropW(h, NOTED, Some(HANDLE(std::ptr::without_provenance_mut(pack(place))))) };
        }
    }
}
fn mend_all(all: &[HWND], last: bool) {
    for &h in all {
        put_right(h);
        if last {
            let _ = unsafe { RemovePropW(h, NOTED) };
        }
    }
}

/// Before our bar takes its room.
pub fn note() {
    let _px = sys::PhysicalPixels::enter();
    note_all(&windows_list::top_level());
}

/// After our bar has gone. Windows needs a moment for the windows that it moves back itself, so this is called a few times
/// from about a second on; with `last` the notes go.
pub fn mend(last: bool) {
    let _px = sys::PhysicalPixels::enter();
    mend_all(&windows_list::top_level(), last);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::caps::tests::{stand_in, unseen_desk};

    const SMALL: Rect = Rect { x: 300, y: 68, w: 900, h: 600 };

    fn moved_by(h: HWND, x: i32, y: i32) {
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        unsafe {
            GetWindowPlacement(h, &mut p).unwrap();
            let r = &mut p.rcNormalPosition;
            (r.left, r.right, r.top, r.bottom) = (r.left + x, r.right + x, r.top + y, r.bottom + y);
            p.showCmd = NOTHING_ELSE;
            SetWindowPlacement(h, &p).unwrap();
        }
    }
    fn end(all: &[HWND]) { all.iter().for_each(|h| { let _ = unsafe { DestroyWindow(*h) }; }) }

    #[test]
    fn only_a_bar_moves_them_like_that() {
        let at = |x, y, w| Rect { x, y, w, h: 600 };
        let noted = at(300, 68, 900);
        assert!(by_a_bar(noted, at(300, 119, 900)) && by_a_bar(noted, at(300, 17, 900)) && by_a_bar(noted, at(300, 170, 900)));
        for other in [noted, at(301, 119, 900), at(300, 119, 901), at(300, 269, 900), at(300, -133, 900)] {
            assert!(!by_a_bar(noted, other), "{other:?}");
        }
        for r in [noted, Rect { x: -1700, y: -40, w: 65535, h: 1 }] {
            assert_eq!(unpack(pack(r)), Some(r));
        }
        assert_eq!(unpack(0), None);
    }

    #[test]
    fn a_maximised_window_gets_its_small_place_back_and_stays_as_it_is() {
        unseen_desk(None);
        let _px = sys::PhysicalPixels::enter();
        let (large, front, small) = (stand_in(SMALL, true, 0), stand_in(SMALL, true, 0), stand_in(SMALL, false, 0));
        let all = [large, front, small];
        let place = small_place(large).expect("maximised").0;
        note_all(&all);
        assert!(small_place(small).is_none() && unsafe { GetPropW(small, NOTED) }.is_invalid(), "a small window is not noted");
        let order = || { let all = windows_list::top_level(); [large, front, small].map(|h| all.iter().position(|w| *w == h)) };
        let _ = unsafe { SetWindowPos(large, Some(front), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        let before = order();
        // As Windows leaves it when the bar goes. Twice, because it may come late.
        for by in [51, 102, -51] {
            moved_by(large, 0, by);
            assert_eq!(small_place(large), Some((Rect { y: place.y + by, ..place }, false)), "moved");
            mend_all(&all, false);
            assert_eq!(small_place(large), Some((place, false)));
        }
        assert!(unsafe { IsZoomed(large) }.as_bool(), "still maximised");
        assert_eq!(order(), before, "in its place among the others");
        // Somebody has given it another small place since then.
        moved_by(large, 40, 51);
        mend_all(&all, true);
        assert_eq!(small_place(large), Some((Rect { x: place.x + 40, y: place.y + 51, ..place }, false)));
        assert!(all.iter().all(|h| unsafe { GetPropW(*h, NOTED) }.is_invalid()), "no note stays");
        end(&all);
    }

    #[test]
    fn a_minimised_one_stays_down_and_a_run_that_ended_badly_is_made_good_by_the_next() {
        unseen_desk(None);
        let _px = sys::PhysicalPixels::enter();
        let h = stand_in(SMALL, true, 0);
        let place = small_place(h).expect("maximised").0;
        note_all(&[h]);
        let _ = unsafe { ShowWindow(h, SW_SHOWMINNOACTIVE) };
        moved_by(h, 0, 51);
        note_all(&[h]);
        assert_eq!(small_place(h), Some((place, true)));
        assert!(unsafe { IsIconic(h) }.as_bool());
        let _ = unsafe { ShowWindow(h, SW_RESTORE) };
        assert!(unsafe { IsZoomed(h) }.as_bool(), "large again when it is opened");
        assert_eq!(small_place(h), Some((place, false)));
        end(&[h]);
    }
}
