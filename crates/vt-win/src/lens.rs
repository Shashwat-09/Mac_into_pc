//! Live glass behind a page of ours. Windows itself blurs what lies behind the window, only inside one round box, and draws
//! that under the page: it moves, hides and stays on top with the window, and costs nothing while it is off.
//! For a window made see-through, on the thread that made it. Other programs are not touched.
use crate::{glassy, sys, Rect};
use std::cell::RefCell;
use windows::core::{Interface, Result, BOOL, HSTRING};
use windows::Foundation::TimeSpan;
use windows::System::DispatcherQueue;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_USE_HOSTBACKDROPBRUSH};
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::{CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT};
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{Compositor, ContainerVisual, RectangleClip, SpriteVisual};
use windows_numerics::{Vector2, Vector3};

/// The box in the window, physical px, and the radius of its corners.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place { pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub r: f32 }

const FADE: i64 = 180;
/// As `#shelf` in dock.css slides: 240 ms, --ease.
const SLIDE: i64 = 240;
const EASE: [Vector2; 2] = [Vector2 { X: 0.2, Y: 0.8 }, Vector2 { X: 0.2, Y: 1.0 }];

struct Glass { on: bool, low: f32, slides: ContainerVisual, sheet: SpriteVisual, clip: RectangleClip }
/// The window it is in.
struct Held { hwnd: i64, glass: Glass, _target: DesktopWindowTarget }

thread_local! {
    static MAKER: RefCell<Option<Compositor>> = const { RefCell::new(None) };
    static GLASS: RefCell<Option<Held>> = const { RefCell::new(None) };
}

fn maker() -> Result<Compositor> {
    if let Some(c) = MAKER.with_borrow(Clone::clone) { return Ok(c); }
    if DispatcherQueue::GetForCurrentThread().is_err() {
        let o = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_NONE };
        std::mem::forget(unsafe { CreateDispatcherQueueController(o) }?); // as long as the thread
    }
    let c = Compositor::new()?;
    MAKER.set(Some(c.clone()));
    Ok(c)
}

fn make(hwnd: i64) -> Result<Held> {
    let (c, h, on) = (maker()?, sys::hwnd(hwnd), BOOL(1));
    unsafe { DwmSetWindowAttribute(h, DWMWA_USE_HOSTBACKDROPBRUSH, (&raw const on).cast(), size_of::<BOOL>() as u32) }?;
    let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(h, false) }?; // under the page
    let glass = Glass::new(&c)?;
    target.SetRoot(&glass.slides)?;
    Ok(Held { hwnd, glass, _target: target })
}

impl Glass {
    fn new(c: &Compositor) -> Result<Glass> {
        let (slides, sheet, clip) = (c.CreateContainerVisual()?, c.CreateSpriteVisual()?, c.CreateRectangleClip()?);
        sheet.SetBrush(&c.CreateHostBackdropBrush()?)?;
        sheet.SetClip(&clip)?;
        sheet.SetOpacity(0.0)?;
        slides.SetIsVisible(false)?;
        slides.Children()?.InsertAtTop(&sheet)?;
        Ok(Glass { on: false, low: 0.0, slides, sheet, clip })
    }

    fn put(&self, p: Place) -> Result<()> {
        let r = Vector2 { X: p.r, Y: p.r };
        self.sheet.SetOffset(Vector3 { X: p.x, Y: p.y, Z: 0.0 })?;
        self.sheet.SetSize(Vector2 { X: p.w, Y: p.h })?;
        self.clip.SetRight(p.w)?;
        self.clip.SetBottom(p.h)?;
        self.clip.SetTopLeftRadius(r)?;
        self.clip.SetTopRightRadius(r)?;
        self.clip.SetBottomLeftRadius(r)?;
        self.clip.SetBottomRightRadius(r)
    }

    fn fade(&self, to: f32) -> Result<()> {
        let a = maker()?.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(1.0, to)?;
        a.SetDuration(ms(FADE))?;
        self.sheet.StartAnimation(&HSTRING::from("Opacity"), &a)
    }

    fn slide(&self, to: f32) -> Result<()> {
        let c = maker()?;
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrameWithEasingFunction(1.0, to, &c.CreateCubicBezierEasingFunction(EASE[0], EASE[1])?)?;
        a.SetDuration(ms(SLIDE))?;
        self.slides.StartAnimation(&HSTRING::from("Offset.Y"), &a)
    }

    fn jump(&self, to: f32) -> Result<()> {
        self.slides.StopAnimation(&HSTRING::from("Offset.Y"))?;
        self.slides.SetOffset(Vector3 { X: 0.0, Y: to, Z: 0.0 })
    }

    /// `low`: so far below its place it stands, with the part of the page it belongs to. `still`: it neither slides nor fades.
    fn set(&mut self, place: Option<Place>, low: f32, still: bool) -> Result<()> {
        if let Some(p) = place { self.put(p)?; }
        if low != self.low {
            // One that nobody sees yet begins where the page is, and slides from there.
            if self.on && !still { self.slide(low)?; } else { self.jump(low)?; }
            self.low = low;
        }
        if self.on != place.is_some() {
            if !self.on { self.slides.SetIsVisible(true)?; }
            let to = if self.on { 0.0 } else { 1.0 };
            if still { self.sheet.StopAnimation(&HSTRING::from("Opacity"))?; self.sheet.SetOpacity(to)?; } else { self.fade(to)?; }
            self.on = !self.on;
        }
        Ok(())
    }
}

fn ms(n: i64) -> TimeSpan { TimeSpan { Duration: n * 10_000 } }

/// Puts the glass there, or takes it away with `None`. `low`: physical px it stands below that place now (it slides there).
/// `still`: at once, for reduced motion. False: this Windows makes none, or not now (transparency is off, or the battery is spared).
pub fn set(hwnd: i64, place: Option<Place>, low: f32, still: bool) -> bool {
    let place = place.filter(|p| p.w >= 1.0 && p.h >= 1.0 && [p.x, p.y, p.w, p.h, p.r].iter().all(|v| v.is_finite()) && glassy::glass_now());
    GLASS.with_borrow_mut(|g| {
        if g.as_ref().is_none_or(|g| g.hwnd != hwnd) {
            if place.is_none() { return false; } // nothing to take away
            *g = None; // of a window that is gone
            *g = make(hwnd).ok();
        }
        let Some(held) = g else { return false };
        if held.glass.set(place, if low.is_finite() { low } else { 0.0 }, still).is_err() { *g = None; return false; }
        place.is_some()
    })
}

/// Some time after it was taken away: while it is only see-through, Windows would go on blurring.
pub fn rest() {
    GLASS.with_borrow(|g| if let Some(Held { glass: g, .. }) = g { if !g.on { let _ = g.slides.SetIsVisible(false); } });
}
/// Longer than the fade.
pub const REST_AFTER: u64 = 400;

/// Whether the two share more than an edge.
pub fn meet(a: Rect, b: Rect) -> bool {
    let over = |a: i32, la: i32, b: i32, lb: i32| (a + la).min(b + lb) - a.max(b);
    over(a.x, a.w, b.x, b.w) >= LEAST && over(a.y, a.h, b.y, b.h) >= LEAST
}
/// Less than that is the edge of a window that only touches.
const LEAST: i32 = 3;

/// Whether an app window lies in that part of the screen. Bars, popups and the desktop do not count.
pub fn window_in(area: Rect) -> bool {
    crate::windows_list::app_windows().any(|h| {
        let mut r = RECT::default();
        let read = unsafe { DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32) };
        read.is_ok() && meet(area, Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_window_that_lies_in_it_counts() {
        let dock = Rect { x: 500, y: 1480, w: 1200, h: 111 };
        assert!(meet(dock, Rect { x: 0, y: 0, w: 2560, h: 1600 }) && meet(dock, Rect { x: 1690, y: 1580, w: 400, h: 400 }));
        assert!(!meet(dock, Rect { x: 0, y: 0, w: 2560, h: 1480 }), "it ends where the dock begins");
        assert!(!meet(dock, Rect { x: 0, y: 0, w: 2560, h: 1482 }), "its shadow line");
        assert!(!meet(dock, Rect { x: 1700, y: 1400, w: 500, h: 200 }) && !meet(dock, Rect { x: 0, y: 1500, w: 0, h: 0 }));
    }

    #[test]
    fn without_a_window_there_is_no_glass() {
        assert!(!set(0, None, 0.0, false));
        assert!(!set(0, Some(Place { x: 0.0, y: 0.0, w: 100.0, h: 50.0, r: 10.0 }), 0.0, false));
        assert!(!set(0, Some(Place { x: f32::NAN, y: 0.0, w: 100.0, h: 50.0, r: 10.0 }), 0.0, true));
        rest();
    }

    /// On visuals that are in no window.
    #[test]
    fn with_reduced_motion_it_is_there_or_away_at_once() {
        let mut g = Glass::new(&maker().unwrap()).unwrap();
        let at = |g: &Glass| (g.sheet.Opacity().unwrap(), g.slides.Offset().unwrap().Y, g.slides.IsVisible().unwrap());
        let place = Some(Place { x: 10.0, y: 20.0, w: 300.0, h: 111.0, r: 34.5 });
        assert_eq!(at(&g), (0.0, 0.0, false));
        g.set(place, 183.0, true).unwrap();
        assert_eq!(at(&g), (1.0, 183.0, true), "it begins below, with the page");
        g.set(place, 0.0, true).unwrap();
        assert_eq!(at(&g), (1.0, 0.0, true));
        g.set(place, 183.0, false).unwrap(); // it slides
        g.set(None, 0.0, false).unwrap(); // it fades and comes back
        g.set(place, 183.0, true).unwrap();
        assert_eq!(at(&g), (1.0, 183.0, true), "nothing that still ran goes on");
        g.set(None, 183.0, true).unwrap();
        assert_eq!(at(&g), (0.0, 183.0, true), "rest() takes it away for good");
    }
}
