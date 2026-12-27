//! Red, yellow and green on all app windows: for each one a layered window of ours, kept right above its title bar.
//! With a normal title bar the lights stand at the left, and a piece in its colour covers the buttons of Windows at the
//! right; between them our window is empty and lets the mouse through. A program that draws its own title bar has tabs or
//! icons at the left, so there the lights stand over its buttons.
//! With `strips` such a program gets a strip of ours above its window instead, with the lights at the left (see `caps`), and
//! its own buttons are only covered.
//! While `frames` colours a normal title bar its title stands at the left after the green button, drawn by us, and the text of
//! Windows is hidden.
//! Nothing of the other window is changed here, that is left to `caps`. It is only looked at, and asked with a time limit.
use crate::{caps, frames, pump, shot, sys, windows_list, Rect};
use std::cell::{Cell, RefCell};
use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, COLORREF, ERROR_ACCESS_DENIED, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CAPTION_BUTTON_BOUNDS, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
    DWMWA_VISIBLE_FRAME_BORDER_THICKNESS, DWMWINDOWATTRIBUTE,
};
use windows::Win32::Graphics::Gdi::{
    AddFontMemResourceEx, ClientToScreen, CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW, GdiFlush, GetGlyphIndicesW, GetTextExtentPoint32W,
    GetTextFaceW, ScreenToClient, SelectObject, SetBkMode, SetTextColor, AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_END_ELLIPSIS, DT_NOPREFIX,
    DT_SINGLELINE, DT_VCENTER, HDC, HFONT, GGI_MARK_NONEXISTING_GLYPHS, OUT_DEFAULT_PRECIS, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, GetWindowDpiAwarenessContext, PhysicalToLogicalPointForPerMonitorDPI, SetThreadDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetDoubleClickTime, GetKeyboardState, GetLastInputInfo, IsWindowEnabled, ReleaseCapture, SetCapture, SetKeyboardState,
    TrackMouseEvent, LASTINPUTINFO,
    TME_LEAVE, TRACKMOUSEEVENT, VK_LBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::*;

// ---------------------------------------------------------------- where the buttons are, without Windows

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Found {
    /// Everything from the first to the last button that answered, and which did: close, minimise, maximise.
    Buttons { area: Rect, seen: [bool; 3] },
    Nothing,
    /// The window did not answer in time: ask again later.
    NoAnswer,
}

const fn is_button(hit: u32) -> bool {
    matches!(hit, HTMINBUTTON | HTMAXBUTTON | HTCLOSE)
}

/// Looks for the buttons at the top right of `frame` (the part of the window that can be seen). `ask` says what is at a
/// point, as WM_NCHITTEST does, or None when there is no answer. `scale`: how many units one css px has.
pub fn find(frame: Rect, scale: f32, ask: &mut dyn FnMut(i32, i32) -> Option<u32>) -> Found {
    for row in [12.0, 22.0, 6.0] {
        match find_in_row(frame, scale, frame.y + (row * scale) as i32, ask) {
            Some(Found::Nothing) => {}
            Some(found) => return found,
            None => return Found::NoAnswer,
        }
    }
    Found::Nothing
}

fn find_in_row(frame: Rect, scale: f32, y: i32, ask: &mut dyn FnMut(i32, i32) -> Option<u32>) -> Option<Found> {
    let css = |n: f32| (n * scale).round() as i32;
    let (step, right) = (css(6.0).max(1), frame.x + frame.w);
    let mut x = right - 1;
    let (mut close, mut first, mut seen) = (None, 0, [false; 3]);
    while x > frame.x && x > right - css(260.0) {
        let hit = ask(x, y)?;
        if hit == HTHELP {
            return Some(Found::Nothing); // the overlay would cover the help button
        }
        if is_button(hit) {
            // The first one need not be the close button: some programs answer only for one of the three.
            close = close.or(Some(x));
            seen[match hit { HTCLOSE => 0, HTMINBUTTON => 1, _ => 2 }] = true;
            first = x;
        } else {
            // Far enough: nothing at the edge, or nothing more beside the last button.
            let end = if close.is_none() { right - css(60.0) } else { first - css(24.0) };
            if x < end {
                break;
            }
        }
        x -= step;
    }
    let Some(close) = close else { return Some(Found::Nothing) };

    // From here on in ever smaller steps to the true edges.
    let left = edge(first, first - step, |x| ask(x, y).map(is_button))?;
    let end = edge(close, (close + step).min(right), |x| ask(x, y).map(is_button))? + 1;
    let inside = (close - css(6.0)).max(left);
    let mut walk = |by: i32| -> Option<i32> {
        let mut at = y;
        while (at - y).abs() < css(64.0) && is_button(ask(inside, at + by)?) {
            at += by;
        }
        edge(at, at + by, |y| ask(inside, y).map(is_button))
    };
    let mut top = walk(-css(4.0).max(1))?;
    let bottom = walk(css(4.0).max(1))? + 1;
    // The upper edge of the buttons is where the window is resized, but it looks like button.
    if top - frame.y <= css(10.0) {
        top = frame.y;
    }
    let area = Rect { x: left, y: top, w: end - left, h: bottom - top };
    Some(if sensible(area, scale) { Found::Buttons { area, seen } } else { Found::Nothing })
}

/// The last place that is still true between `yes` (true) and `no` (false).
fn edge(mut yes: i32, mut no: i32, mut ask: impl FnMut(i32) -> Option<bool>) -> Option<i32> {
    while (yes - no).abs() > 1 {
        let middle = yes + (no - yes) / 2;
        if ask(middle)? { yes = middle } else { no = middle }
    }
    Some(yes)
}

fn sensible(area: Rect, scale: f32) -> bool {
    let (w, h) = (area.w as f32 / scale, area.h as f32 / scale);
    (16.0..=240.0).contains(&w) && (14.0..=64.0).contains(&h)
}

/// The part to cover so that nothing of the buttons is left, whatever the two sources say. `hits`: what the window
/// answered, `told`: what Windows says, `three`: it has more than a close button.
fn cover(frame: Rect, hits: Option<(Rect, [bool; 3])>, told: Option<Rect>, three: bool, scale: f32) -> Rect {
    let css = |n: f32| (n * scale).ceil() as i32;
    let right = frame.x + frame.w;
    if let Some((area, _)) = hits.filter(|(_, seen)| seen[0] && (!three || (seen[1] && seen[2]))) {
        return area;
    }
    let told = told.filter(|r| {
        let (beside, down) = (right - r.x - r.w, r.y - frame.y);
        sensible(*r, scale) && (-css(12.0)..=css(24.0)).contains(&beside) && (-css(12.0)..=css(24.0)).contains(&down)
    });
    let end = match hits {
        Some((area, [true, ..])) => area.x + area.w,
        _ => right, // the close button did not answer, but it is there
    };
    let mut start = end - css(46.0) * if three { 3 } else { 1 };
    for r in hits.map(|h| h.0).into_iter().chain(told) {
        start = start.min(r.x);
    }
    if let Some((area, [_, false, true])) = hits {
        let each = if hits.is_some_and(|h| h.1[0]) { area.w / 2 } else { area.w };
        start = start.min(area.x - each); // minimise stands beside maximise and is as wide
    }
    let start = start.max(frame.x);
    let (y, h) = hits.map(|h| h.0).or(told).map_or((frame.y, css(32.0)), |r| (r.y, r.h));
    Rect { x: start, y, w: end - start, h }
}

/// Explorer without tabs (Control Panel) answers as if its buttons were as narrow as those of old: Windows draws them wider, and
/// says so. Only for Explorer, because in other programs something of their own may stand there.
fn as_drawn(answered: Rect, told: Option<Rect>, scale: f32) -> Rect {
    let (end, near) = (answered.x + answered.w, (24.0 * scale) as i32);
    let start = told.filter(|t| sensible(*t, scale) && (t.x + t.w - end).abs() <= near).map_or(answered.x, |t| t.x.min(answered.x));
    Rect { x: start, w: end - start, ..answered }
}

fn common(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    Rect { x, y, w: (a.x + a.w).min(b.x + b.w) - x, h: (a.y + a.h).min(b.y + b.h) - y }
}

/// Where the lights stand.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Side {
    /// At the left, over the icon, in a piece `lights` wide. At the right `cover` hides the buttons of Windows.
    Left { lights: i32, cover: i32 },
    /// Over the buttons of the program.
    Right,
    /// On a strip of ours above the program. What is lower than `bar` lies behind the program.
    Cap { bar: i32 },
}
impl Side {
    /// Both pieces of a small title bar touch: nothing of Windows is left between them.
    fn meets(self, w: i32) -> bool {
        matches!(self, Side::Left { lights, cover } if lights + cover >= w)
    }
    fn discs(self, w: i32, h: i32, scale: f32) -> Discs {
        match self {
            Side::Left { .. } => discs(w, h, scale, true),
            Side::Right => discs(w, h, scale, false),
            Side::Cap { bar } => discs_from(w, bar, scale, true, 9.0),
        }
    }
}

/// The room for the lights at the left of a bar.
fn lights_wide(scale: f32) -> i32 {
    (85.0 * scale).round() as i32
}

/// For a normal title bar `strip` wide whose buttons take `cover`. In a small window the two pieces meet, and nothing of the bar
/// itself is left between them.
fn side_of(strip: i32, cover: i32, scale: f32) -> Side {
    if strip >= least_width(scale) { Side::Left { lights: lights_wide(scale), cover } } else { Side::Right }
}

/// The colour under the buttons, from places beside them, and whether it is one calm colour rather than a picture.
fn ground_of(samples: &[Rgb]) -> Option<(Rgb, bool)> {
    let alike = |a: &Rgb, b: &Rgb| a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 10);
    let near = |c: &Rgb| samples.iter().filter(|s| alike(c, s)).count();
    let same = |c: &Rgb| samples.iter().filter(|s| *s == c).count();
    let best = samples.iter().max_by_key(|c| (near(c), same(c)))?;
    if near(best) * 10 >= samples.len() * 6 {
        return Some((*best, true));
    }
    let mean = |i: usize| (samples.iter().map(|s| s[i] as usize).sum::<usize>() / samples.len()) as u8;
    Some(([mean(0), mean(1), mean(2)], false))
}

/// More than two moves in a row that came too late: better no lights than lights that trail behind.
#[derive(Default)]
struct Lag(u32);
impl Lag {
    fn too_far(&mut self, moved_on: bool) -> bool {
        self.0 = if moved_on { self.0 + 1 } else { 0 };
        self.0 > 2
    }
}

/// The mouse button went down on a light. Times are the milliseconds of Windows, which start again at 2^32.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Press { target: i64, light: usize, at: u32 }

/// Told to whoever has asked with `on_rest`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Rest {
    /// The pointer rests on the green button of this window. `button`: where that is on the screen.
    On { hwnd: i64, button: Rect },
    /// It has left the button, or the button is gone. A press does not end it: whoever was told sees that for himself.
    Off,
}

/// The pointer on the green button: said once when it stays, and once when it goes. Pressed before that: only when it comes again.
#[derive(Default)]
struct Stay { on: bool, told: bool }
impl Stay {
    /// True: it has just come, so the time begins.
    fn over(&mut self, on: bool) -> bool {
        let was = std::mem::replace(&mut self.on, on);
        on && !was
    }
    /// True: it was told, so the end is told too.
    fn ended(&mut self) -> bool {
        std::mem::take(&mut self.told)
    }
    /// The time is over. True: it is still there.
    fn waited(&mut self) -> bool {
        self.told |= self.on;
        self.on
    }
}

/// Whether a press can be meant for the window that has the lights since `changed`. One from before was made on another
/// window, and one shortly after is the second half of a double click that closed or minimised that other window.
fn meant(at: u32, changed: u32, double_click: u32) -> bool {
    // Times before the change come out just below 2^32. Ten minutes is far more than a message can wait.
    const BEFORE: u32 = u32::MAX - 600_000;
    (double_click..BEFORE).contains(&at.wrapping_sub(changed))
}

/// The light to act on when the button comes up on `up` (window and light).
fn clicked(down: Option<Press>, up: Option<(i64, usize)>, changed: u32, double_click: u32) -> Option<usize> {
    let down = down.filter(|d| up == Some((d.target, d.light)) && meant(d.at, changed, double_click))?;
    Some(down.light)
}

/// What a press beside the lights hits. At the upper edge the window is made larger, as without us.
fn bar_hit(y: i32, resizable: bool, scale: f32) -> u32 {
    if resizable && (y as f32) < 4.0 * scale { HTTOP } else { HTCAPTION }
}

/// The second press of a double click: soon and near. `near`: how far apart the two may be.
fn is_double(before: Option<(u32, i32, i32)>, now: (u32, i32, i32), time: u32, near: (i32, i32)) -> bool {
    before.is_some_and(|b| now.0.wrapping_sub(b.0) <= time && (now.1 - b.1).abs() <= near.0 && (now.2 - b.2).abs() <= near.1)
}

/// What to do for a window that was told to move.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Step { Wait, Release, Done }

/// A window was told to move with the pointer. A busy program begins late, when the person may long have let go; nobody
/// tells it then, and it would stick to the pointer. So this looks at both until the move is over.
#[derive(Default)]
struct Drag {
    /// It did move with the pointer.
    moved: bool,
    /// Since when the button is up.
    up: Option<Instant>,
    released: Option<Instant>,
}
impl Drag {
    /// Long enough for a program that is busy but does answer.
    const LATE: Duration = Duration::from_secs(6);
    /// `up`: the button is up, `moving`: the window follows the pointer, `hung`: the program takes no messages at all.
    fn step(&mut self, up: bool, moving: bool, hung: bool, now: Instant) -> Step {
        self.moved |= moving;
        if !up {
            self.up = None;
            return if self.moved && !moving { Step::Done } else { Step::Wait };
        }
        let since = *self.up.get_or_insert(now);
        if moving {
            // The program may just be taking the release itself. Once a second is enough: it may be slow.
            let soon = self.released.is_some_and(|t| now.duration_since(t) < Duration::from_secs(1));
            if since == now || soon {
                return Step::Wait;
            }
            self.released = Some(now);
            return Step::Release;
        }
        if hung {
            self.up = Some(now);
        } else if self.moved || now.duration_since(since) >= Drag::LATE {
            return Step::Done;
        }
        Step::Wait
    }
}

/// Far enough from the press to be meant as a drag.
fn is_drag(from: (i32, i32), to: (i32, i32), near: (i32, i32)) -> bool {
    (to.0 - from.0).abs() > near.0 || (to.1 - from.1).abs() > near.1
}

/// The colour for the overlay. `seen`: on the screen now, None when something is in front of it. `before`: the last one
/// known. `should`: what a normal title bar has. A remembered one counts for nothing after a new theme (`stale`) or while
/// `frames` colours the bar, except for programs with their own bar: nobody knows what they will have.
fn ground_for(seen: Option<(Rgb, bool)>, before: Option<(Rgb, bool)>, should: Option<(Rgb, bool)>, stale: bool, coloured: bool) -> Option<(Rgb, bool)> {
    let old = should.is_some() && (stale || coloured);
    seen.or(before.filter(|_| !old)).or(should)
}

/// What is above a window, from it upwards.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Above { Ours, Unseen, ItsOwn, Foreign }

/// Only what nobody sees may be between the window and our overlay, and what belongs to the window.
fn nothing_between(mut above: impl Iterator<Item = Above>) -> bool {
    above.find(|a| matches!(a, Above::Ours | Above::Foreign)) == Some(Above::Ours)
}

/// Something that may be done only so often.
#[derive(Default)]
struct Pace(Option<Instant>);
impl Pace {
    /// None: now, and it counts as done. Otherwise how long to wait.
    fn go(&mut self, now: Instant, gap: Duration) -> Option<Duration> {
        let wait = self.0.and_then(|last| (last + gap).checked_duration_since(now)).filter(|w| !w.is_zero());
        if wait.is_none() {
            self.0 = Some(now);
        }
        wait
    }
}

/// How often a window without buttons is asked. For each window by itself: another one of the same program may have some.
#[derive(Default)]
struct Patience { tries: u32, gave_up: Option<Instant> }
impl Patience {
    fn anew(&mut self) {
        self.tries = 0;
    }
    /// Asked enough for a minute.
    fn rests(&self, now: Instant) -> bool {
        self.gave_up.is_some_and(|t| now.duration_since(t) < Duration::from_secs(60))
    }
    /// It has no buttons. True: ask again soon, a program that is still starting may draw them a little later.
    /// `known`: it had some before, so it is never given up.
    fn none(&mut self, known: bool, now: Instant) -> bool {
        self.tries += 1;
        let more = self.tries <= 2;
        if !more && !known {
            self.gave_up = Some(now);
        }
        more
    }
    /// It gave no answer, or cannot be seen now. True: ask again soon.
    fn silent(&mut self) -> bool {
        self.tries += 1;
        self.tries <= 5
    }
}

/// Where the title begins: a little right of the green light, as in a plain window of the Mac. The first letter stands about one
/// more to the right.
fn title_from(d: &Discs, scale: f32) -> i32 {
    (d.x[2] + d.r + 15.0 * scale).round() as i32
}

/// Where the title stands in a bar `w` wide, and how wide it may be. It ends before the covered buttons of Windows. In a small
/// window, where less than 80 css px are left there, it goes on over their cover, which is plain ground.
fn title_place(w: i32, from: i32, cover: i32, text: i32, scale: f32) -> Option<(i32, i32)> {
    let css = |n: f32| (n * scale).round() as i32;
    let edge = w - css(13.0);
    let before = if cover > 0 { w - cover - css(8.0) } else { edge };
    let room = before.max(from + css(80.0)).min(edge) - from;
    (text > 0 && room >= css(24.0)).then(|| (from, text.min(room)))
}

// ---------------------------------------------------------------- the drawing, without Windows

type Rgb = [u8; 3];
/// Red, yellow and green, small drops of glass: the colour at the upper end of each and at the lower one. First in a light window,
/// where the light comes out below: in between they are `--close`, `--min` and `--zoom` of our pages. Then in a dark one, where they
/// are nearly even and the green is less yellow.
const DROPS: [[[Rgb; 2]; 3]; 2] = [
    [[[243, 108, 97], [238, 152, 145]], [[246, 186, 63], [251, 220, 98]], [[116, 212, 58], [174, 225, 137]]],
    [[[247, 92, 97], [236, 104, 111]], [[245, 201, 63], [238, 205, 72]], [[96, 197, 91], [104, 194, 99]]],
];
/// What falls through each of them onto a light bar around it. On a dark one it is their lower colour.
const GLOWS: [Rgb; 3] = [[255, 150, 132], [255, 208, 92], [158, 236, 96]];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub ground: Rgb,
    /// False: a picture or a gradient is behind, so only a capsule is laid over the buttons.
    pub calm: bool,
    /// The window has a round corner here.
    pub corner: bool,
    /// How thick the line around the window is, in pixels. It stays outside the overlay, so the corner is rounder inside it.
    pub edge: i32,
    /// Close, minimise, maximise: what the window has. The others are grey.
    pub has: [bool; 3],
    /// The pointer is over the lights.
    pub signs: bool,
    pub pressed: Option<usize>,
    pub zoomed: bool,
    /// Behind other windows the lights are grey until the pointer comes.
    pub front: bool,
    pub side: Side,
}

struct Discs { x: [f32; 3], y: f32, r: f32, gap: f32 }

/// At the left or right end, on whole pixels so that all three have the same edge. As large as in our own windows, and at the
/// left the first one stands 16 from the edge of the window, as in a small window of the Mac: the line around it is outside.
fn discs(w: i32, h: i32, scale: f32, left: bool) -> Discs {
    discs_from(w, h, scale, left, if left { 8.0 } else { 13.0 })
}

fn discs_from(w: i32, h: i32, scale: f32, left: bool, margin: f32) -> Discs {
    let css = |n: f32| (n * scale).round();
    let d = css(14.0).min(h as f32 - 4.0).max(1.0);
    let gap = css(9.0).min((d * 9.0 / 14.0).ceil()); // in a bar too low for them all of it is smaller
    let group = d * 3.0 + gap * 2.0;
    let margin = css(margin).min(((w as f32 - group) / 2.0).floor()).max(0.0);
    let left = if left { margin } else { w as f32 - margin - group };
    let y = ((h as f32 - d) / 2.0).floor() + d / 2.0;
    Discs { x: [0.0, 1.0, 2.0].map(|n| left + d / 2.0 + n * (d + gap)), y, r: d / 2.0, gap }
}

/// Space for three lights with 10 css px on both sides.
fn least_width(scale: f32) -> i32 {
    (80.0 * scale).ceil() as i32
}

/// Which light is under a point. The spaces between them belong to the nearest one.
fn light_at(x: i32, y: i32, w: i32, h: i32, scale: f32, left: bool) -> Option<usize> {
    light_in(&discs(w, h, scale, left), x, y, scale)
}

fn light_in(d: &Discs, x: i32, y: i32, scale: f32) -> Option<usize> {
    let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
    if (y - d.y).abs() > d.r + 4.0 * scale {
        return None;
    }
    d.x.iter().position(|cx| (x - cx).abs() <= d.r + d.gap / 2.0)
}

fn mix(a: [f32; 3], b: [f32; 3], share: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * share)
}

/// One button at a point inside it. `x`, `y`: from its middle, in shares of the radius. `drop`: its colours, None for one that is
/// grey. `rim`: how much of the pixel is its edge. In a light window that edge is dark at both sides and nearly gone above and
/// below, in a dark one it shines above and below.
fn glass(drop: Option<[Rgb; 2]>, ground: [f32; 3], dark: bool, (x, y): (f32, f32), rim: f32) -> [f32; 3] {
    let (down, end) = ((y + 1.0) / 2.0, if dark { [255.0; 3] } else { [0.0; 3] });
    let fill = match drop {
        Some([top, bottom]) => mix(top.map(f32::from), bottom.map(f32::from), down),
        None if dark => mix(ground, end, 0.19 - 0.03 * down),
        None => mix(ground, end, 0.065 - 0.035 * down),
    };
    if rim == 0.0 {
        return fill;
    }
    let at = |c: f32| (c.abs().min(1.0).powi(4), c.abs().min(1.0).powi(16));
    let edge = if dark {
        let (wide, narrow) = at(y);
        0.03 + 0.26 * wide + 0.36 * narrow
    } else {
        let (wide, narrow) = at(x);
        (0.05 + 0.23 * wide + 0.3 * narrow) * if drop.is_some() { 1.0 } else { 0.6 }
    };
    mix(fill, end, edge * rim)
}

/// Distance from a line.
fn line(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (px, py, bx, by) = (p.0 - a.0, p.1 - a.1, b.0 - a.0, b.1 - a.1);
    let along = ((px * bx + py * by) / (bx * bx + by * by)).clamp(0.0, 1.0);
    (px - bx * along).hypot(py - by * along)
}

/// How far a point is outside the sign (negative: inside), in shares of the radius. Our own drawings.
fn sign(which: usize, x: f32, y: f32, zoomed: bool) -> f32 {
    const THICK: f32 = 0.115;
    match which {
        0 => line((x, y), (-0.36, -0.36), (0.36, 0.36)).min(line((x, y), (-0.36, 0.36), (0.36, -0.36))) - THICK,
        1 => line((x, y), (-0.52, 0.0), (0.52, 0.0)) - THICK,
        _ => {
            // Two triangles, each the other one turned by half a turn: pointing outwards, or inwards to get smaller.
            let half = |x: f32, y: f32| {
                if zoomed {
                    (x + 0.1).max(y + 0.1).max((-x - y - 0.82) / std::f32::consts::SQRT_2)
                } else {
                    (-0.46 - x).max(-0.46 - y).max((x + y + 0.2) / std::f32::consts::SQRT_2)
                }
            };
            half(x, y).min(half(-x, -y))
        }
    }
}

/// The overlay as premultiplied blue, green, red, alpha.
pub fn paint(w: i32, h: i32, look: &Look, scale: f32) -> Vec<u8> {
    let (w, h) = (w.max(0), h.max(0));
    let (wide, high) = (w as f32, h as f32);
    // Everything between the two pieces stays empty.
    let (first, second) = match look.side {
        Side::Left { lights, cover } => (lights.clamp(0, w), (w - cover).clamp(0, w)),
        Side::Right => (w, w),
        // In a strip the middle is plain ground, filled in below.
        Side::Cap { .. } => (((100.0 * scale).ceil() as i32).clamp(0, w), (w - (10.0 * scale).ceil() as i32).clamp(0, w)),
    };
    let left = look.side != Side::Right;
    let d = look.side.discs(w, h, scale);
    let coloured = look.front || look.signs;
    let ground = look.ground.map(f32::from);
    let dark = caps::is_dark(look.ground);
    let share = |outside: f32| (0.5 - outside).clamp(0.0, 1.0);
    let (rim, shine) = ((if dark { 0.9 } else { 0.75 } * scale).max(0.75), 1.6 * scale);
    let mut out = vec![0u8; w as usize * h as usize * 4];
    if let Side::Cap { .. } = look.side {
        let [r, g, b] = look.ground;
        for row in out.chunks_mut((w as usize * 4).max(4)) {
            row[first as usize * 4..second.max(first) as usize * 4].as_chunks_mut::<4>().0.fill([b, g, r, 255]);
        }
    }
    for py in 0..h {
        for px in (0..first).chain(second.max(first)..w) {
            let (x, y) = (px as f32 + 0.5, py as f32 + 0.5);
            let mut alpha = if !look.calm {
                let half = high / 2.0;
                let cx = x.clamp(half, (wide - half).max(half));
                // Never quite nothing: a click beside the capsule must not reach the button under it.
                share((x - cx).hypot(y - half) - (half - scale)).max(1.0 / 255.0)
            } else {
                let r = (8.0 * scale - look.edge as f32).max(1.0);
                let cx = if x > wide - r { wide - r } else if left && x < r { r } else { x };
                if look.corner && y < r && cx != x { share((x - cx).hypot(y - r) - r) } else { 1.0 }
            };
            if matches!(look.side, Side::Left { .. }) && px < first && first < second {
                // The start of the title is under the lights: it fades out instead of being cut.
                alpha *= ((first as f32 - x) / (9.0 * scale)).clamp(0.0, 1.0);
            }
            let mut colour = ground.map(|c| c * alpha);
            for i in 0..3 {
                let away = (x - d.x[i]).hypot(y - d.y);
                let drop = (look.has[i] && coloured).then_some(DROPS[dark as usize][i]);
                if drop.is_some() && away > d.r && away < d.r + shine {
                    let (glow, strong) = if dark { (DROPS[1][i][1], 0.12) } else { (GLOWS[i], 0.26) };
                    let near = (1.0 - (away - d.r) / shine).powi(2) * strong * alpha;
                    colour = [0, 1, 2].map(|c| glow[c] as f32 * near + colour[c] * (1.0 - near));
                    alpha = near + alpha * (1.0 - near);
                }
                let cover = share(away - d.r);
                if cover == 0.0 {
                    continue;
                }
                let place = ((x - d.x[i]) / d.r, (y - d.y) / d.r);
                let mut fill = glass(drop, ground, dark, place, 1.0 - (share(away - d.r + rim) / cover).min(1.0));
                if look.has[i] && look.pressed == Some(i) {
                    fill = mix(fill, [0.0; 3], 0.22);
                }
                if look.signs && look.has[i] {
                    fill = mix(fill, [0.0; 3], 0.66 * share(sign(i, place.0, place.1, look.zoomed) * d.r));
                }
                colour = [0, 1, 2].map(|c| fill[c] * cover + colour[c] * (1.0 - cover));
                alpha = cover + alpha * (1.0 - cover);
            }
            let byte = |v: f32| v.round().clamp(0.0, 255.0) as u8;
            let a = byte(alpha * 255.0);
            let at = (py as usize * w as usize + px as usize) * 4;
            out[at..at + 4].copy_from_slice(&[byte(colour[2]).min(a), byte(colour[1]).min(a), byte(colour[0]).min(a), a]);
        }
    }
    out
}

/// How well a text can be read on a ground, as WCAG counts it: 1 to 21.
pub(crate) fn contrast(a: Rgb, b: Rgb) -> f32 {
    let light = |c: Rgb| {
        let [r, g, b] = c.map(|v| { let v = v as f32 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } });
        0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
    };
    let (a, b) = (light(a), light(b));
    a.max(b) / a.min(b)
}

/// The colour of the title: as on the Mac, and as much stronger as the bar needs. A strip can have any colour: where white is not
/// enough on a dark one, the title is dark.
fn ink(ground: Rgb, front: bool) -> Rgb {
    let dark = caps::is_dark(ground) && contrast([255; 3], ground) >= 4.5;
    let [_, r, g, b] = frames::text_colour(dark, front).to_be_bytes();
    let (mut ink, end) = ([r, g, b], if dark { [255.0; 3] } else { [0.0; 3] });
    while contrast(ink, ground) < 4.5 && ink != end.map(|v| v as u8) {
        ink = [0, 1, 2].map(|i| (ink[i] as f32 + (end[i] - ink[i] as f32).clamp(-9.0, 9.0)) as u8);
    }
    ink
}

/// A written line: how much of each pixel it covers, and where it starts.
struct Line { x: i32, w: i32, cover: Vec<u8> }

/// Puts the title on a finished picture `w` wide.
fn lay(picture: &mut [u8], w: i32, line: &Line, ink: Rgb) {
    let colour = [ink[2], ink[1], ink[0], 255];
    for (i, &c) in line.cover.iter().enumerate().filter(|(_, c)| **c > 0) {
        let (x, y) = (line.x + i as i32 % line.w, i as i32 / line.w);
        let at = (y * w + x) as usize * 4;
        if (0..w).contains(&x) && at + 4 <= picture.len() {
            for (under, ink) in picture[at..at + 4].iter_mut().zip(colour) {
                *under = ((ink as u32 * c as u32 + *under as u32 * (255 - c as u32) + 127) / 255) as u8;
            }
        }
    }
}

/// The font of our own windows, for this process only. It is part of the program, as in the pages.
static INTER: LazyLock<bool> = LazyLock::new(|| {
    static FILE: &[u8] = include_bytes!("../../../ui/fonts/Inter-Bold.ttf");
    let mut count = 0u32;
    // SAFETY: `count` is written by the call. Windows keeps a copy of the font until the process ends.
    let added = unsafe { AddFontMemResourceEx(FILE.as_ptr().cast(), FILE.len() as u32, None, &raw mut count) };
    !added.is_invalid() && count > 0
});

/// Bold in the size of the title bars. Inter when it has every letter of the text, otherwise a face of Windows, which
/// takes the letters of other scripts from its companions. The newer one is not on every Windows 11.
fn title_font(dc: HDC, text: &[u16], scale: f32) -> Option<HFONT> {
    const LAST: &str = "Segoe UI";
    for face in ["Inter", "Segoe UI Variable Text", LAST] {
        let ours = face == "Inter";
        if ours && !*INTER {
            continue;
        }
        let (name, size) = (sys::wide(face), -(13.0 * scale).round() as i32);
        let font = unsafe {
            CreateFontW(size, 0, 0, 0, 700, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, PCWSTR(name.as_ptr()))
        };
        if font.is_invalid() {
            return None;
        }
        let mut got = [0u16; 64];
        let old = unsafe { SelectObject(dc, font.into()) };
        unsafe { GetTextFaceW(dc, Some(&mut got)) };
        let right = face == LAST || sys::from_wide(&got).eq_ignore_ascii_case(face);
        if right && (!ours || has_all(dc, text)) {
            return Some(font);
        }
        unsafe {
            SelectObject(dc, old);
            let _ = DeleteObject(font.into());
        }
    }
    None
}

/// The font in `dc` has every letter. Letters of two parts (emoji) count as missing.
fn has_all(dc: HDC, text: &[u16]) -> bool {
    let (mut line, mut glyphs) = (text.to_vec(), vec![0u16; text.len()]);
    line.push(0);
    let n = unsafe { GetGlyphIndicesW(dc, PCWSTR(line.as_ptr()), text.len() as i32, glyphs.as_mut_ptr(), GGI_MARK_NONEXISTING_GLYPHS) };
    n as usize == text.len() && !glyphs.contains(&0xffff)
}

/// The title for a bar of this size, cut with an ellipsis when it is too long. `from` and `cover` as in `title_place`. None: no
/// room, or Windows cannot write.
fn write_title(title: &str, w: i32, h: i32, (from, cover): (i32, i32), scale: f32) -> Option<Line> {
    let mut text: Vec<u16> = title.encode_utf16().collect();
    if text.is_empty() || h <= 0 {
        return None;
    }
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let font = title_font(dc, &text, scale);
        let mut size = SIZE::default();
        let place = font.filter(|_| GetTextExtentPoint32W(dc, &text, &mut size).as_bool());
        let place = place.and_then(|_| title_place(w, from, cover, size.cx, scale));
        let mut line = None;
        if let Some((x, wide)) = place {
            // One pixel more on both sides, for letters that lean out.
            let full = wide + 2;
            let mut bits = core::ptr::null_mut();
            if let Ok(bitmap) = CreateDIBSection(Some(dc), &picture_info(full, h), DIB_RGB_COLORS, &mut bits, None, 0) {
                let old = SelectObject(dc, bitmap.into());
                SetBkMode(dc, TRANSPARENT);
                SetTextColor(dc, COLORREF(0xff_ffff));
                let mut r = RECT { left: 1, top: 0, right: 1 + wide, bottom: h };
                let done = DrawTextW(dc, &mut text, &mut r, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
                let _ = GdiFlush();
                if done != 0 && !bits.is_null() {
                    // SAFETY: the bitmap has 32 bits for each pixel and lives until DeleteObject below.
                    let all = core::slice::from_raw_parts(bits.cast::<u8>(), full as usize * h as usize * 4);
                    line = Some(Line { x: x - 1, w: full, cover: all.as_chunks::<4>().0.iter().map(|c| c[1]).collect() });
                }
                SelectObject(dc, old);
                let _ = DeleteObject(bitmap.into());
            }
        }
        let _ = DeleteDC(dc); // before the font, which it still holds
        if let Some(font) = font {
            let _ = DeleteObject(font.into());
        }
        line
    }
}

fn picture_info(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

// ---------------------------------------------------------------- questions to Windows

/// The title as Windows knows it. The program is not asked: it may hang.
fn title_of(h: HWND) -> String {
    let mut b = [0u16; 512];
    let n = unsafe { InternalGetWindowText(h, &mut b) }.max(0) as usize;
    let text = String::from_utf16_lossy(&b[..n.min(b.len())]);
    text.trim().chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// Nobody can see it, whatever its style says.
pub(crate) fn unseen(h: HWND) -> bool {
    !unsafe { IsWindowVisible(h) }.as_bool()
        || dwm::<u32>(h, DWMWA_CLOAKED).unwrap_or(0) != 0
        || rect_of(h).is_none_or(|r| r.w <= 0 || r.h <= 0)
        || crate::folders::is_veiled(sys::raw(h))
}

/// Whether `ours` lies above the target and under every other window that lies above it.
fn is_right_above(h: HWND, ours: HWND) -> bool {
    let above = std::iter::successors(Some(h), |w| unsafe { GetWindow(*w, GW_HWNDPREV) }.ok()).skip(1).take(60);
    let kinds = above.map(|w| {
        if w == ours {
            Above::Ours
        } else if unseen(w) {
            Above::Unseen
        } else if unsafe { GetAncestor(w, GA_ROOTOWNER) } == h {
            Above::ItsOwn
        } else {
            Above::Foreign
        }
    });
    topmost(ours) == topmost(h) && nothing_between(kinds)
}

/// One of the windows with which we draw on others.
pub(crate) fn is_overlay(h: HWND) -> bool {
    sys::class_name(h) == "MacIntoPcLights"
}

/// Whether `ours` lies behind the target, with nothing between them that anybody sees.
pub(crate) fn is_right_below(h: HWND, ours: HWND) -> bool {
    let mut below = std::iter::successors(Some(h), |w| unsafe { GetWindow(*w, GW_HWNDNEXT) }.ok()).skip(1).take(60);
    below.find(|&w| w == ours || !unseen(w)) == Some(ours)
}

/// The mouse button that counts as the left one is up, whoever has the mouse.
fn button_is_up() -> bool {
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    unsafe { GetAsyncKeyState(if swapped { VK_RBUTTON } else { VK_LBUTTON }.0 as i32) >= 0 }
}

/// Windows moves or resizes this window with the pointer at the moment.
fn is_moving(h: HWND) -> bool {
    let mut i = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    unsafe { GetGUIThreadInfo(sys::window_ids(h).1, &mut i) }.is_ok() && i.flags.contains(GUI_INMOVESIZE) && i.hwndMoveSize == h
}

pub(crate) fn style(h: HWND) -> u32 {
    unsafe { GetWindowLongPtrW(h, GWL_STYLE) as u32 }
}
pub(crate) fn topmost(h: HWND) -> bool {
    unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 }
}
fn iconic(h: HWND) -> bool {
    unsafe { IsIconic(h) }.as_bool()
}
pub(crate) fn sized(r: RECT) -> Rect {
    Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
}
pub(crate) fn rect_of(h: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r) }.ok()?;
    Some(sized(r))
}
pub(crate) fn dwm<T: Default>(h: HWND, what: DWMWINDOWATTRIBUTE) -> Option<T> {
    let mut value = T::default();
    unsafe { DwmGetWindowAttribute(h, what, (&raw mut value).cast(), size_of::<T>() as u32) }.ok()?;
    Some(value)
}
fn front() -> Option<HWND> {
    let h = unsafe { GetAncestor(GetForegroundWindow(), GA_ROOT) };
    (!h.is_invalid()).then_some(h)
}

/// While this lives the thread measures like the window does. A program that knows nothing of the scale of the screen
/// is enlarged by Windows and counts in its own, larger pixels.
pub(crate) struct PixelsOf(DPI_AWARENESS_CONTEXT);
impl PixelsOf {
    pub(crate) fn enter(h: HWND) -> PixelsOf {
        PixelsOf(unsafe { SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(h)) })
    }
}
impl Drop for PixelsOf {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
}

/// Asks a window what is at a point of the screen. All questions together have a time limit too.
struct Asker { h: HWND, until: Instant, refused: bool }
impl Asker {
    fn one(&mut self, h: HWND, x: i32, y: i32) -> Option<u32> {
        if self.refused || Instant::now() > self.until {
            return None;
        }
        let place = LPARAM((((y as u16 as u32) << 16) | x as u16 as u32) as i32 as isize);
        let mut hit = 0usize;
        // SMTO_BLOCK: nobody can call into this thread while it waits.
        let how = SMTO_ABORTIFHUNG | SMTO_BLOCK;
        let answered = unsafe { SendMessageTimeoutW(h, WM_NCHITTEST, WPARAM(0), place, how, 30, Some(&mut hit)) }.0 != 0;
        if !answered {
            self.refused = unsafe { GetLastError() } == ERROR_ACCESS_DENIED;
        }
        answered.then_some(hit as u32)
    }

    /// Title bars made of a child window (Terminal, Explorer, Store apps) only answer when that child is asked.
    fn ask(&mut self, x: i32, y: i32) -> Option<u32> {
        let first = self.one(self.h, x, y)?;
        let (mut h, mut hit) = (self.h, first);
        for _ in 0..3 {
            if hit != HTCLIENT && hit != HTCAPTION && hit != HTNOWHERE && hit != HTTRANSPARENT as u32 {
                break;
            }
            let mut p = POINT { x, y };
            if !unsafe { ScreenToClient(h, &mut p) }.as_bool() {
                break;
            }
            let child = unsafe { ChildWindowFromPointEx(h, p, CWP_SKIPINVISIBLE) };
            if child.is_invalid() || child == h {
                break;
            }
            h = child;
            hit = self.one(h, x, y)?;
        }
        Some(if is_button(hit) || hit == HTHELP { hit } else { first })
    }
}

/// What makes a known place wrong when it changes.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Kind { dpi: u32, zoomed: bool, style: u32 }
fn kind(h: HWND) -> Kind {
    let shape = WS_CAPTION.0 | WS_THICKFRAME.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0;
    Kind { dpi: unsafe { GetDpiForWindow(h) }, zoomed: unsafe { IsZoomed(h) }.as_bool(), style: style(h) & shape }
}

/// Where the overlay goes, measured from the edges of the window.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place { kind: Kind, side: Side, left: i32, right: i32, top: i32, w: i32, h: i32, scale: f32, edge: i32 }
impl Place {
    fn is_left(&self) -> bool {
        matches!(self.side, Side::Left { .. })
    }
    fn is_cap(&self) -> bool {
        matches!(self.side, Side::Cap { .. })
    }
    fn on(&self, window: Rect) -> Rect {
        let end = window.x + window.w - self.right;
        // At the left it is as wide as the title bar, whatever width that has now, and a strip is as wide as its window.
        let w = if self.side != Side::Right { (window.w - self.left - self.right).max(1) } else { self.w };
        Rect { x: end - w, y: window.y + self.top, w, h: self.h }
    }
}

/// Err(true): no buttons. Err(false): no answer yet.
fn measure(h: HWND) -> Result<Place, bool> {
    let kind = kind(h);
    let bar = frames::title_bar(h);
    let ex = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32;
    // Without a system menu Windows draws no buttons. From right to left they stand on the other side.
    if (bar.is_some() && kind.style & WS_SYSMENU.0 == 0) || ex & WS_EX_LAYOUTRTL.0 != 0 {
        return Err(true);
    }
    let real = rect_of(h).ok_or(false)?;
    let mut seen = dwm::<RECT>(h, DWMWA_EXTENDED_FRAME_BOUNDS).map(sized).filter(|r| r.w > 0 && r.h > 0).unwrap_or(real);
    if kind.zoomed {
        // The edge of a maximised window is outside the screen.
        if let Some((screen, _)) = sys::monitor_rects(sys::monitor_of(h)) {
            seen = common(seen, sized(screen));
        }
    }
    let own_scale = kind.dpi.max(48) as f32 / 96.0;
    let three = kind.style & (WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0) != 0;
    let (area, own, ratio) = {
        let _px = PixelsOf::enter(h);
        let own = rect_of(h).filter(|r| r.w > 0 && r.h > 0).ok_or(false)?;
        let ratio = real.w as f32 / own.w as f32;
        let to_own = |n: i32| (n as f32 / ratio).round() as i32;
        let frame = Rect { x: own.x + to_own(seen.x - real.x), y: own.y + to_own(seen.y - real.y), w: to_own(seen.w), h: to_own(seen.h) };
        let told = dwm::<RECT>(h, DWMWA_CAPTION_BUTTON_BOUNDS).map(sized).map(|r| Rect { x: own.x + r.x, y: own.y + r.y, ..r });
        let area = if bar.is_some() {
            // No question to the window: Windows draws these, also when the program hangs. A help button stays free.
            cover(frame, None, told.filter(|_| three || ex & WS_EX_CONTEXTHELP.0 == 0), three, own_scale)
        } else {
            let mut asker = Asker { h, until: Instant::now() + Duration::from_millis(100), refused: false };
            match find(frame, own_scale, &mut |x, y| asker.ask(x, y)) {
                // Refused: it runs as administrator and would not take our clicks either.
                _ if asker.refused => return Err(true),
                Found::Nothing => return Err(true),
                Found::NoAnswer => return Err(false),
                Found::Buttons { area, seen } => {
                    let all = cover(frame, Some((area, seen)), told, three, own_scale);
                    if sys::class_name(h) == "CabinetWClass" { as_drawn(all, told, own_scale) } else { all }
                }
            }
        };
        (area, own, ratio)
    };
    let to_real = |n: i32| (n as f32 * ratio).round() as i32;
    let scale = own_scale * ratio;
    // The line around the window stays, also where it is two pixels thick.
    let thick = dwm::<u32>(h, DWMWA_VISIBLE_FRAME_BORDER_THICKNESS).filter(|t| (1..=8).contains(t)).map(|t| t as i32);
    let border = if kind.zoomed { 0 } else { thick.unwrap_or(scale.round() as i32).max(1) };
    let (start, limit, top) = (seen.x + border, seen.x + seen.w - border, seen.y + border);
    let from = real.x + to_real(area.x - own.x);
    let (side, end, top, bottom) = match bar {
        Some(bar) => {
            // Narrower than its three buttons: when it grows they are all there.
            let all = if three && from <= start { (138.0 * scale).round() as i32 } else { 0 };
            (side_of(limit - start, (limit - from).max(all), scale), limit, top, real.y + to_real(bar))
        }
        None => {
            let (from, to) = (real.y + to_real(area.y - own.y), real.y + to_real(area.y + area.h - own.y));
            (Side::Right, limit.min(real.x + to_real(area.x + area.w - own.x)), top.max(from), to)
        }
    };
    // A dialog with nothing but a close button gives a little of its title for the lights. A program with its own bar may get a
    // strip, and then only its buttons are covered: see `widened`.
    let w = if bar.is_some() { (end - from).max(least_width(scale)).min(end - start) } else { end - from };
    let much = side == Side::Right && w > end - from && w * 2 > seen.w;
    if much || w <= 0 || bottom - top < (14.0 * scale) as i32 {
        return Err(true);
    }
    Ok(Place { kind, side, left: start - real.x, right: real.x + real.w - end, top: top - real.y, w, h: bottom - top, scale, edge: border })
}

/// The lights over the buttons of a program without a strip need their room, also where it has only one button. None: that would
/// be more than half of the window.
fn widened(place: Place, window: Rect) -> Option<Place> {
    let (least, seen) = (least_width(place.scale), window.w - 2 * (place.left - place.edge));
    if place.side != Side::Right || place.w >= least {
        return Some(place);
    }
    (least * 2 <= seen).then_some(Place { w: least, ..place })
}

/// For a program that draws its own bar and tells nobody where its buttons are: a place without a size. Only for the main
/// window of a program, not for what it shows for a moment.
fn bare(h: HWND) -> Option<Place> {
    let kind = kind(h);
    let ex = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32;
    let owned = unsafe { GetWindow(h, GW_OWNER) }.is_ok_and(|o| !o.is_invalid());
    let real = rect_of(h)?;
    let own = {
        let _px = PixelsOf::enter(h);
        rect_of(h).filter(|r| r.w > 0)?
    };
    let main = kind.style & WS_MINIMIZEBOX.0 != 0 && ex & (WS_EX_LAYOUTRTL.0 | WS_EX_TOPMOST.0) == 0 && !owned;
    let scale = kind.dpi.max(48) as f32 / 96.0 * (real.w as f32 / own.w as f32);
    (main && frames::title_bar(h).is_none()).then_some(Place { kind, side: Side::Right, left: 0, right: 0, top: 0, w: 0, h: 0, scale, edge: 0 })
}

/// The place over the buttons, up to the very edge of the window: under a strip there is no line around it. `right`, `top`:
/// where that edge is, measured from the window.
fn to_the_edge(p: Place, right: i32, top: i32) -> Place {
    let beside = if p.right == right + p.edge { p.edge } else { 0 };
    let above = if p.top == top + p.edge { p.edge } else { 0 };
    Place { right: p.right - beside, w: p.w + beside, top: p.top - above, h: p.h + above, edge: 0, ..p }
}

/// The upper right corner of a program under its strip, as it is on the screen. None when anything lies on it.
fn corner_of(h: HWND, place: &Place) -> Option<shot::Pixels> {
    let Side::Cap { bar } = place.side else { return None };
    let (at, css) = (place.on(rect_of(h)?), |n: f32| (n * place.scale).round() as i32);
    let w = css(200.0).min(at.w);
    let area = Rect { x: at.x + at.w - w, y: at.y + bar, w, h: css(44.0) };
    let free = (0..15).all(|i| {
        let (x, y) = (area.x + 1 + (area.w - 3) * (i % 5) / 4, area.y + caps::LINE + 1 + (area.h - caps::LINE - 3) * (i / 5) / 2);
        unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) == h }
    });
    free.then(|| shot::screen(area)).flatten()
}

/// Where to look for the colour of a program under its strip at `at`: along its upper edge, not as far as the round corner, nor
/// as the covered buttons. Where they leave less than 6 css px, right below them. Not known: as wide as three of them are.
fn under_strip(at: Rect, bar: i32, buttons: Option<Rect>, scale: f32) -> Rect {
    let css = |n: f32| (n * scale) as i32;
    let (x, h) = (at.x + css(12.0), css(3.0).max(2));
    let row = Rect { x, y: at.y + bar + css(2.0).max(caps::LINE), w: (at.w - css(172.0)).max(css(24.0)), h };
    match buttons.map(|b| (b.x - css(4.0) - x, b.y + b.h + css(2.0))) {
        Some((w, _)) if w >= css(6.0) => Rect { w, ..row },
        Some((_, below)) => Rect { y: below, w: at.w - 2 * css(12.0), ..row },
        None => row,
    }
}

/// Colours just left of the buttons, or for a strip those of the program under it. `buttons`: what the patch covers there. One
/// picture of that part instead of many single pixels: each look costs a frame. None when another window is in front of it.
fn sample(h: HWND, at: Rect, place: &Place, buttons: Option<Rect>) -> Option<(Rgb, bool)> {
    let css = |n: f32| (n * place.scale) as i32;
    let beside = |from: i32, buttons: i32| {
        let left = (buttons - css(28.0)).max(from);
        Rect { x: left, y: at.y, w: buttons - css(4.0) - left, h: at.h }
    };
    let strip = match place.side {
        Side::Left { lights, cover } => beside(at.x + lights, at.x + at.w - cover),
        Side::Right => beside(rect_of(h)?.x + css(2.0), at.x),
        Side::Cap { bar } => under_strip(at, bar, buttons, place.scale),
    };
    if strip.w <= 0 {
        return None;
    }
    let free = [strip.x, strip.x + strip.w - 1].into_iter().all(|x| {
        let root = unsafe { GetAncestor(WindowFromPoint(POINT { x, y: strip.y + strip.h / 2 }), GA_ROOT) };
        root == h
    });
    if !free {
        return None;
    }
    let p = shot::screen(strip)?;
    let mut samples = Vec::new();
    for row in 1..=4 {
        for column in 0..6 {
            let i = ((p.h * row / 5 * p.w + p.w * column / 6) * 4) as usize;
            samples.push([*p.rgba.get(i)?, *p.rgba.get(i + 1)?, *p.rgba.get(i + 2)?]);
        }
    }
    ground_of(&samples)
}

/// What the lights cover on a window, and what Windows and the window itself say about its buttons. For trials.
#[derive(Debug, Clone)]
pub struct Measured {
    pub normal: bool,
    pub covered: Rect,
    pub told: Option<Rect>,
    pub answered: Option<Rect>,
    /// The overlay is there: it can be seen, and it lies right above the window.
    pub visible: bool,
    pub in_order: bool,
}

/// The overlay on a window, for trials.
pub fn overlay(hwnd: i64) -> Option<i64> {
    overlay_on(sys::hwnd(hwnd)).map(sys::raw)
}

/// The overlay on this window, whichever thread or process made it.
fn overlay_on(h: HWND) -> Option<HWND> {
    let mut ours = windows_list::top_level().into_iter().filter(|&w| is_overlay(w));
    ours.find(|&w| unsafe { GetWindowLongPtrW(w, GWLP_USERDATA) } as i64 == sys::raw(h))
}

pub fn measured(hwnd: i64) -> Option<Measured> {
    let _px = sys::PhysicalPixels::enter();
    let h = sys::hwnd(hwnd);
    let (place, window) = (measure(h).ok()?, rect_of(h)?);
    let at = place.on(window);
    let covered = match place.side {
        Side::Left { cover, .. } => Rect { x: at.x + at.w - cover, w: cover, ..at },
        Side::Right | Side::Cap { .. } => at,
    };
    let told = dwm::<RECT>(h, DWMWA_CAPTION_BUTTON_BOUNDS).map(sized).map(|r| Rect { x: window.x + r.x, y: window.y + r.y, ..r });
    let mut asker = Asker { h, until: Instant::now() + Duration::from_millis(500), refused: false };
    let frame = dwm::<RECT>(h, DWMWA_EXTENDED_FRAME_BOUNDS).map_or(window, sized);
    let answered = match find(frame, place.scale, &mut |x, y| asker.ask(x, y)) {
        Found::Buttons { area, .. } => Some(area),
        _ => None,
    };
    let ours = overlay_on(h);
    let (visible, in_order) = (ours.is_some_and(|o| !unseen(o)), ours.is_some_and(|o| is_right_above(h, o)));
    Some(Measured { normal: place.is_left(), covered, told, answered, visible, in_order })
}

// ---------------------------------------------------------------- the overlays

const CLASS: PCWSTR = w!("MacIntoPcLights");
const EVENTS: u32 = WM_APP + 1;
const THEME: u32 = WM_APP + 2;
const MOUSE_LEFT: u32 = 0x02a3; // WM_MOUSELEAVE
/// `frames` has given a window another title bar, or taken it back.
const DRESS: u32 = WM_APP + 3;
const LATER: usize = 1;
const TICK: usize = 2;
const NAME: usize = 3;
const ORDER: usize = 4;
const HOLD: usize = 5;
const REST: usize = 6;
/// So long the pointer stays on the green button before it is told.
const RESTS: u32 = 450;
/// How often to look whether a window that moves with the pointer still should.
const HELD: u32 = 80;
/// Programs with a moving sign in their title change it many times a second.
const NAMES: Duration = Duration::from_millis(250);
const ORDERS: Duration = Duration::from_millis(100);
/// A bar that plays with its colours must not make all overlays look again and again.
const ALL: Duration = Duration::from_secs(30);
/// The look after a change: animations are over, and `frames` has given the title bar its colour.
const SETTLED: u32 = 350;
/// The look after a window with a strip was put somewhere else.
const SOON: u32 = 120;
const AGAIN: u32 = 1000;
/// A program may paint its title bar anew without telling anybody. Only looked for in front and while somebody is there.
const WATCH: u32 = 2000;
/// More windows than anybody looks at. Each one costs a picture as wide as its title bar.
const MOST: usize = 40;

struct Hook(HWINEVENTHOOK);
impl Drop for Hook {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWinEvent(self.0) };
    }
}
fn hook(first: u32, last: u32, pid: u32, tid: u32) -> Result<Hook, String> {
    let hook = unsafe { SetWinEventHook(first, last, None, Some(on_win_event), pid, tid, WINEVENT_OUTOFCONTEXT) };
    if hook.is_invalid() { Err("Windows did not let Mac_into_pc follow the windows.".into()) } else { Ok(Hook(hook)) }
}

/// The hidden windows of all crews, for `frames`, which lives on another thread.
static HUBS: Mutex<Vec<i64>> = Mutex::new(Vec::new());

/// Called by `frames`: the title bar of this window has another colour now, or its own again.
pub(crate) fn bar_changed(raw: i64) {
    for &hub in HUBS.lock().unwrap_or_else(PoisonError::into_inner).iter() {
        let _ = unsafe { PostMessageW(Some(sys::hwnd(hub)), DRESS, WPARAM(raw as usize), LPARAM(0)) };
    }
}

type Hear = Box<dyn Fn(Rest) + Send>;
static HEAR: Mutex<Option<Hear>> = Mutex::new(None);

/// `hear` is told when the pointer rests on a green button and when it goes, on the thread of the lights: it must not wait.
pub fn on_rest(hear: impl Fn(Rest) + Send + 'static) {
    *HEAR.lock().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(hear));
}

fn say(what: Rest) {
    if let Some(hear) = HEAR.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
        hear(what);
    }
}

thread_local! {
    static CREW: RefCell<Option<Crew>> = const { RefCell::new(None) };
    /// Events wait here until the thread is free, so none is lost while a window is being asked.
    static INBOX: RefCell<Vec<(u32, i64)>> = const { RefCell::new(Vec::new()) };
    /// Our hidden window, and all windows that have lights, for the event callback.
    static HUB: Cell<i64> = const { Cell::new(0) };
    static TARGETS: RefCell<Vec<i64>> = const { RefCell::new(Vec::new()) };
    /// When another window came to the front, or one went away by a click on a light.
    static CHANGED: Cell<u32> = const { Cell::new(0) };
}

unsafe extern "system" fn on_win_event(_: HWINEVENTHOOK, event: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    let raw = sys::raw(h);
    if event == EVENT_OBJECT_REORDER {
        // Only the order of the windows themselves: this event also tells of every list and every row of buttons.
        if h == unsafe { GetDesktopWindow() } {
            keep(event, raw);
        }
        return;
    }
    // No window at all is news too when it is about the front: nothing is in front now.
    if object != OBJID_WINDOW.0 || child != CHILDID_SELF as i32 || (h.is_invalid() && event != EVENT_SYSTEM_FOREGROUND) {
        return;
    }
    let opens = matches!(event, EVENT_OBJECT_SHOW | EVENT_OBJECT_UNCLOAKED);
    let known = || TARGETS.with_borrow(|t| t.contains(&raw));
    // Most windows that open are buttons, menus and tooltips.
    if event == EVENT_SYSTEM_FOREGROUND || known() || (opens && unsafe { GetAncestor(h, GA_ROOT) } == h) {
        keep(event, raw);
    }
}

fn keep(event: u32, raw: i64) {
    let hub = HUB.get();
    if hub == 0 {
        return;
    }
    INBOX.with_borrow_mut(|inbox| {
        // Moves that wait together are one move.
        let folds = matches!(event, EVENT_OBJECT_LOCATIONCHANGE | EVENT_OBJECT_NAMECHANGE | EVENT_OBJECT_REORDER);
        if inbox.last() == Some(&(event, raw)) || (folds && inbox.contains(&(event, raw))) {
            return;
        }
        inbox.push((event, raw));
        let told = inbox.len() > 1 || unsafe { PostMessageW(Some(sys::hwnd(hub)), EVENTS, WPARAM(0), LPARAM(0)) }.is_ok();
        if !told {
            inbox.clear(); // so that the next event tries again
        }
    });
}

unsafe extern "system" fn on_message(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        EVENTS | THEME | DRESS | WM_TIMER | WM_MOUSEMOVE | MOUSE_LEFT | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_XBUTTONUP => {
            let _ = CREW.try_with(|c| {
                let Ok(mut c) = c.try_borrow_mut() else { return };
                let Some(c) = c.as_mut().filter(|c| !c.broken) else { return };
                // A panic must not leave this function: it would end the whole program.
                if catch_unwind(AssertUnwindSafe(|| c.on(h, msg, wp, lp))).is_err() {
                    c.broken = true;
                    c.overlays.clear();
                }
            });
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_DPICHANGED => LRESULT(0), // the size comes from the target
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DWMCOLORIZATIONCOLORCHANGED | WM_DISPLAYCHANGE => {
            if sys::raw(h) == HUB.get() {
                let _ = unsafe { PostMessageW(Some(h), THEME, WPARAM(0), LPARAM(0)) };
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

fn no_drawing<E>(_: E) -> String {
    "Windows did not let Mac_into_pc draw the window buttons.".into()
}

/// The kind of all windows we draw here. Once more does nothing.
fn register(instance: HINSTANCE) {
    let class = WNDCLASSW {
        lpfnWndProc: Some(on_message),
        hInstance: instance, // no pointer: it is another one at the upper edge
        lpszClassName: CLASS,
        ..Default::default()
    };
    // Fails when it is there already, and it stays: taken away, it would be missing for one that is just starting.
    unsafe { RegisterClassW(&class) };
}

fn new_window(instance: HINSTANCE) -> Result<HWND, String> {
    crate::upright::stay_up();
    let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    unsafe { CreateWindowExW(ex, CLASS, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(instance), None) }.map_err(no_drawing)
}

/// Nobody touched mouse or keyboard for a while.
fn nobody_there() -> bool {
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe { GetLastInputInfo(&mut last).as_bool() && GetTickCount().wrapping_sub(last.dwTime) > WATCH + 1000 }
}

/// All overlays, one for each window that has lights.
struct Crew {
    hub: HWND,
    instance: HINSTANCE,
    /// Stay on this window, whatever is in front (the example).
    only: Option<HWND>,
    hooks: Vec<Hook>,
    /// On the threads of the targets only, so the pointer and all other programs do not wake us.
    near: HashMap<(u32, u32), Vec<Hook>>,
    overlays: Vec<Overlay>,
    /// All look again because one saw a new colour.
    all: Pace,
    orders: Pace,
    broken: bool,
    /// Programs with a bar of their own get a strip above it.
    strips: bool,
    _px: sys::PhysicalPixels,
}

impl Crew {
    fn new(only: Option<HWND>) -> Result<Crew, String> {
        let px = sys::PhysicalPixels::enter();
        let instance: HINSTANCE = unsafe { GetModuleHandleW(None) }.map_err(no_drawing)?.into();
        register(instance);
        let mut c = Crew {
            hub: new_window(instance)?,
            instance,
            only,
            hooks: Vec::new(),
            near: HashMap::new(),
            overlays: Vec::new(),
            all: Pace::default(),
            orders: Pace::default(),
            broken: false,
            strips: false,
            _px: px,
        };
        // For the example nothing outside its own process is watched.
        let pid = only.map_or(0, |h| sys::window_ids(h).0);
        // The last pair is how Store apps go away and come back. Not on the thread of the target: the shell may do it.
        for (first, last) in [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW),
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
        ] {
            c.hooks.push(hook(first, last, pid, 0)?);
        }
        if only.is_none() {
            c.hooks.push(hook(EVENT_OBJECT_REORDER, EVENT_OBJECT_REORDER, 0, 0)?);
        }
        HUB.set(sys::raw(c.hub));
        HUBS.lock().unwrap_or_else(PoisonError::into_inner).push(sys::raw(c.hub));
        let there = only.map_or_else(windows_list::top_level, |h| vec![h]);
        there.into_iter().for_each(|h| c.adopt(h));
        Ok(c)
    }

    /// Before the first look, which comes with a timer.
    fn with_strips(mut self) -> Crew {
        self.strips = true;
        self.overlays.iter_mut().for_each(|o| o.strips = true);
        self
    }

    /// Lights for this window from now on, if it is one that can have them.
    fn adopt(&mut self, h: HWND) {
        if self.overlays.len() >= MOST || self.overlays.iter().any(|o| o.target == h) {
            return;
        }
        let wanted = match self.only {
            Some(only) => h == only,
            None => unsafe { IsWindowVisible(h) }.as_bool() && frames::is_dressable(h),
        };
        let ids = sys::window_ids(h);
        if !wanted || ids.0 == 0 {
            return;
        }
        if let Entry::Vacant(near) = self.near.entry(ids) {
            let hooks: Result<Vec<_>, _> = [
                (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
                (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
                (EVENT_OBJECT_DESTROY, EVENT_OBJECT_DESTROY),
                (EVENT_OBJECT_HIDE, EVENT_OBJECT_HIDE),
                (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_NAMECHANGE), // the two stand side by side
            ]
            .into_iter()
            .map(|(first, last)| hook(first, last, ids.0, ids.1))
            .collect();
            let Ok(hooks) = hooks else { return }; // what cannot be followed gets no lights
            near.insert(hooks);
        }
        if let Ok(hwnd) = new_window(self.instance) {
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, sys::raw(h) as isize) }; // for overlay_on()
            let mut o = Overlay::new(hwnd, h, ids);
            (o.strips, o.trial) = (self.strips, self.only.is_some());
            o.later(SETTLED);
            self.overlays.push(o);
        }
        self.remember();
    }

    fn remember(&mut self) {
        TARGETS.set(self.overlays.iter().map(|o| sys::raw(o.target)).collect());
        let overlays = &self.overlays;
        self.near.retain(|ids, _| overlays.iter().any(|o| o.ids == *ids));
    }

    fn on(&mut self, hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) {
        if msg == EVENTS {
            for (event, h) in INBOX.take() {
                self.on_event(event, sys::hwnd(h));
            }
            return;
        }
        if msg == THEME {
            for o in &mut self.overlays {
                o.patience.anew();
                o.stale = true; // a covered window would keep the old colour
                o.later(SETTLED * 3); // programs take their time
            }
            return;
        }
        if msg == DRESS {
            if let Some(o) = self.overlays.iter_mut().find(|o| sys::raw(o.target) == wp.0 as i64) {
                o.dressed();
            }
            return;
        }
        if hwnd == self.hub {
            if msg == WM_TIMER {
                self.reorder();
            }
            return;
        }
        let Some(i) = self.overlays.iter().position(|o| o.hwnd == hwnd) else {
            let covers = |o: &&mut Overlay| o.patch.as_ref().is_some_and(|p| p.hwnd == hwnd);
            if let Some(o) = self.overlays.iter_mut().find(covers) {
                o.on_patch(msg, wp, lp);
            }
            return;
        };
        if msg != WM_TIMER {
            self.overlays[i].mouse(msg, wp, lp);
        } else if wp.0 == TICK {
            // What changed the one (`frames` going on or off) may have changed all.
            if self.overlays[i].tick() && self.all.go(Instant::now(), ALL).is_none() {
                self.overlays.iter().for_each(|o| o.later(SETTLED));
            }
        } else if wp.0 == HOLD {
            self.overlays[i].hold();
        } else if wp.0 == REST {
            self.overlays[i].rested();
        } else if wp.0 == NAME {
            self.overlays[i].name_waits = false;
            self.overlays[i].renamed();
        } else if !self.overlays[i].look() {
            self.overlays.remove(i);
            self.remember();
        }
    }

    fn on_event(&mut self, event: u32, h: HWND) {
        if event == EVENT_SYSTEM_FOREGROUND {
            return self.turn_front();
        }
        if event == EVENT_OBJECT_REORDER {
            return self.reorder();
        }
        let Some(i) = self.overlays.iter().position(|o| o.target == h) else {
            if matches!(event, EVENT_OBJECT_SHOW | EVENT_OBJECT_UNCLOAKED) {
                self.adopt(h);
            }
            return;
        };
        if event == EVENT_OBJECT_DESTROY {
            self.overlays.remove(i);
            self.remember();
        } else {
            self.overlays[i].on_event(event);
        }
    }

    fn turn_front(&mut self) {
        let front = front();
        CHANGED.set(unsafe { GetTickCount() });
        if let Some(h) = front {
            self.adopt(h);
        }
        for o in &mut self.overlays {
            let now = front == Some(o.target);
            let turned = std::mem::replace(&mut o.front, now) != now;
            if turned {
                o.point(o.over);
                o.patience.anew();
                o.sight.anew();
                o.later(SETTLED); // the title bar gets another colour
            }
        }
        self.restack(); // the order of all windows is new, not only that of these two
    }

    /// At once or by the timer, but never more often than the pace allows. Every restack counts, whoever asked for it.
    fn reorder(&mut self) {
        match self.orders.go(Instant::now(), ORDERS) {
            None => {
                let _ = unsafe { KillTimer(Some(self.hub), ORDER) };
                self.restack();
            }
            Some(wait) => {
                unsafe { SetTimer(Some(self.hub), ORDER, wait.as_millis() as u32 + 1, None) };
            }
        }
    }

    /// A window went to the back, or stays above the others now: its lights go with it, or away.
    fn restack(&mut self) {
        for o in self.overlays.iter_mut().filter(|o| o.shown) {
            if !o.raise() {
                o.hide();
                o.later(SETTLED);
            }
        }
    }
}

impl Drop for Crew {
    fn drop(&mut self) {
        HUBS.lock().unwrap_or_else(PoisonError::into_inner).retain(|&h| h != sys::raw(self.hub));
        HUB.set(0);
        TARGETS.take();
        self.near.clear();
        self.hooks.clear();
        // All windows at once, so that their order stays.
        let mut crowned = Vec::new();
        for o in &mut self.overlays {
            o.let_go();
            if std::mem::take(&mut o.crowned) {
                crowned.push(o.target);
            }
        }
        if !crowned.is_empty() {
            caps::undo_all(windows_list::top_level().into_iter().filter(|h| crowned.contains(h)).collect());
        }
        self.overlays.clear();
        let _ = unsafe { DestroyWindow(self.hub) };
    }
}

struct Overlay {
    hwnd: HWND,
    target: HWND,
    /// Process and thread: Windows gives the number of a closed window to a new one.
    ids: (u32, u32),
    front: bool,
    place: Option<Place>,
    ground: Option<(Rgb, bool)>,
    /// The colour was seen under another theme.
    stale: bool,
    /// The title is ours to show, on a dark or a light bar: `frames` has coloured it, or the bar is so small that we cover it whole.
    dark: Option<bool>,
    title: String,
    names: Pace,
    name_waits: bool,
    /// The picture on the overlay has the title in it.
    written: bool,
    /// What `frames` was told last about it.
    told: bool,
    painted: Option<Painted>,
    /// Of the target, when the overlay was put on it last.
    size: (i32, i32),
    shown: bool,
    over: bool,
    pressed: Option<Press>,
    stay: Stay,
    lag: Lag,
    patience: Patience,
    /// The last press on the bar beside the lights: time and place on the screen.
    bar_press: Option<(u32, i32, i32)>,
    /// The button is down on the bar and has not moved far yet: place on the screen, and whether it was at the upper edge.
    armed: Option<(i32, i32, bool)>,
    drag: Option<Drag>,
    /// When it was told to move, as long as no move has come of it.
    ordered: Option<Instant>,
    /// The two threads whose input is one while the drag begins and runs.
    joined: Option<(u32, u32)>,
    /// A strip above the program when it draws its own bar.
    strips: bool,
    /// The window was named by hand and may be ours.
    trial: bool,
    /// `caps` has changed the target, or is about to.
    crowned: bool,
    /// It has a strip, and does not say where its own buttons are.
    bare: bool,
    /// Its buttons, found by sight.
    sight: caps::Sight,
    /// Nobody has looked at this window yet: it has just opened.
    fresh: bool,
    patch: Option<Patch>,
    /// It is large by us, as a zoomed window on the Mac.
    large: Option<caps::Large>,
    /// It does not take the size of a large window: while it is maximised its lights stand at the right.
    no_zoom: bool,
    fight: caps::Fight,
}

/// What is on an overlay: look, width, height, scale, the title with its ground, and whether a line ends the strip.
type Painted = (Look, i32, i32, f32, Option<bool>, String, bool);

/// Above a program that has a strip. It hides the buttons of the program and takes the clicks that were meant for them, and it
/// hides the outermost line at its upper edge, which can have another colour. The rest of it is empty and lets the mouse through.
struct Patch { hwnd: HWND, buttons: Option<Place>, ground: Option<Rgb>, painted: Option<Covered>, shown: bool }

/// What is on a patch: width, height, colour of the line, and the buttons with theirs.
type Covered = (i32, i32, Rgb, Option<(Rect, Rgb)>);

impl Patch {
    fn new() -> Option<Patch> {
        let instance = unsafe { GetModuleHandleW(None) }.ok()?;
        Some(Patch { hwnd: new_window(instance.into()).ok()?, buttons: None, ground: None, painted: None, shown: false })
    }

    /// The colour around the buttons as it is now, or as it was.
    fn look(&mut self, h: HWND) {
        let seen = self.buttons.and_then(|b| sample(h, b.on(rect_of(h)?), &b, None));
        self.ground = seen.map(|s| s.0).or(self.ground);
    }

    /// Where it lies for a window at this place, and where on it the buttons are.
    fn places(&self, window: Rect, strip: &Place) -> (Rect, Option<Rect>) {
        let at = strip.on(window);
        let top = at.y + if let Side::Cap { bar } = strip.side { bar } else { 0 };
        let buttons = self.buttons.map(|b| b.on(window)).map(|b| Rect { x: b.x - at.x, y: b.y - top, ..b });
        (Rect { x: at.x, y: top, w: at.w, h: buttons.map_or(0, |b| b.y + b.h).max(caps::LINE) }, buttons)
    }

    /// Right above its window. When that cannot be done it is not seen at all. `line`: the colour of the strip.
    fn lay(&mut self, h: HWND, strip: &Place, line: Rgb, front: bool) {
        let done = rect_of(h).is_some_and(|window| {
            let (at, buttons) = self.places(window, strip);
            let done = self.draw(at, buttons, line, strip.scale) && put_at(self.hwnd, at);
            caps::tell_cover(self.hwnd, h, buttons.map_or(at, |b| Rect { x: at.x + b.x, y: at.y + b.y, ..b }));
            done
        });
        if !done || !raise_above(h, self.hwnd, front) {
            return self.hide();
        }
        if !self.shown {
            let _ = unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
            self.shown = true;
        }
    }

    fn draw(&mut self, at: Rect, buttons: Option<Rect>, line: Rgb, scale: f32) -> bool {
        let buttons = buttons.map(|b| (b, self.ground.unwrap_or(line)));
        let new = Some((at.w, at.h, line, buttons));
        if self.painted != new {
            // A little less round than the window, or the outermost pixels of its close button would shine through.
            let done = put_picture(self.hwnd, at.w, at.h, &caps::cover(at.w, at.h, line, buttons, 7.0 * scale));
            self.painted = if done { new } else { None };
        }
        self.painted.is_some()
    }

    fn hide(&mut self) {
        let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        self.shown = false;
    }
}

impl Drop for Patch {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

impl Overlay {
    fn new(hwnd: HWND, target: HWND, ids: (u32, u32)) -> Overlay {
        Overlay {
            hwnd,
            target,
            ids,
            front: front() == Some(target),
            place: None,
            ground: None,
            stale: false,
            dark: None,
            title: String::new(),
            names: Pace::default(),
            name_waits: false,
            written: false,
            told: false,
            painted: None,
            size: (0, 0),
            shown: false,
            over: false,
            pressed: None,
            stay: Stay::default(),
            lag: Lag::default(),
            patience: Patience::default(),
            bar_press: None,
            armed: None,
            drag: None,
            ordered: None,
            joined: None,
            strips: false,
            trial: false,
            crowned: false,
            bare: false,
            sight: caps::Sight::default(),
            fresh: true,
            patch: None,
            large: None,
            no_zoom: false,
            fight: caps::Fight::default(),
        }
    }

    fn is_cap(&self) -> bool {
        self.place.is_some_and(|p| p.is_cap())
    }

    fn steered(&self) -> bool {
        self.drag.is_some() || self.joined.is_some() || is_moving(self.target)
    }

    /// The place on a strip above the program, or the one over its buttons when it gets no strip. None: it was told to go
    /// somewhere else, so look again.
    fn crown(&mut self, h: HWND, over: Place) -> Option<Place> {
        let may = self.strips && over.side == Side::Right && !(over.kind.zoomed && self.no_zoom);
        let scene = if may && caps::may_have(h, self.trial, over.w > 0, over.scale) { caps::scene(h, over.scale, self.steered()) } else { None };
        let Some(scene) = scene else {
            self.uncrown();
            return Some(over);
        };
        self.still_large();
        if std::mem::take(&mut self.fresh) && self.large.is_none() {
            self.large = caps::found_large(h, &scene);
            self.crowned |= self.large.is_some();
        }
        let mut plan = caps::plan(&scene, self.large);
        if plan == caps::Plan::Ended {
            self.large = None;
            caps::forget_large(h);
            plan = caps::plan(&scene, None);
        }
        match plan {
            caps::Plan::Stay { strip } => {
                self.crowned = true;
                if !caps::wear(h, &scene) {
                    self.uncrown();
                    return Some(over);
                }
                caps::keep(h, &scene);
                self.large = self.large.map(caps::Large::came);
                if self.large.is_none() && !self.steered() {
                    caps::remember(h);
                }
                let (real, bar) = (scene.window, caps::height(over.scale));
                let (left, right, top) = (strip.x - real.x, real.x + real.w - strip.x - strip.w, strip.y - real.y);
                self.patch = self.patch.take().or_else(Patch::new);
                if let Some(patch) = self.patch.as_mut().filter(|_| over.w > 0) {
                    patch.buttons = Some(to_the_edge(over, right, top + bar));
                }
                return Some(Place { side: Side::Cap { bar }, left, right, top, w: strip.w, h: strip.h, edge: 0, ..over });
            }
            caps::Plan::Wait => return None,
            _ => {}
        }
        // From here on it would have to go somewhere else. One that was given up is not moved any more, but above, where there is
        // room for a strip, it has one like any other.
        // The second step to the same size is the same correction.
        let step = plan == caps::Plan::Refused || self.large.is_some_and(|l| l.asked());
        match if step { self.fight.again(Instant::now()) } else { self.fight.go(Instant::now()) } {
            caps::Turn::Soon => return None,
            caps::Turn::Now if self.follow_plan(h, plan) => return None,
            // It always goes back, or Windows refuses: it is left alone from now on.
            _ => self.fight.give_up(),
        }
        if self.large.is_some_and(|l| l.asked()) {
            caps::maximise(h, true); // on its way to a size that it never had
        }
        self.uncrown();
        Some(over)
    }

    /// Somebody else may have ended it: `caps::home`, before a window is put into a half.
    fn still_large(&mut self) {
        self.large = self.large.filter(|_| caps::zoomed(sys::raw(self.target)));
    }

    fn follow_plan(&mut self, h: HWND, plan: caps::Plan) -> bool {
        self.crowned = true;
        match plan {
            caps::Plan::Move { to, by, cut } => caps::shift(h, to, by, cut),
            caps::Plan::Enlarge(to) => {
                self.large = Some(caps::Large::ask(self.large, to));
                caps::enlarge(h, to)
            }
            caps::Plan::Home => {
                self.large = None;
                caps::go_home(h)
            }
            caps::Plan::Refused => {
                (self.large, self.no_zoom) = (None, true);
                caps::maximise(h, true);
                true
            }
            _ => true,
        }
    }

    /// The green light and a double click on the strip: large as on the Mac, or back to the earlier place. At once, without
    /// a moment as a maximised window.
    fn zoom(&mut self) {
        let h = self.target;
        self.still_large();
        let scene = self.place.and_then(|p| caps::scene(h, p.scale, false));
        let to = scene.filter(|_| !self.no_zoom && !self.fight.lost()).map(|s| caps::large_place(&s));
        let done = if self.large.is_some() {
            self.follow_plan(h, caps::Plan::Home)
        } else {
            to.is_some_and(|to| self.follow_plan(h, caps::Plan::Enlarge(to)))
        };
        if !done {
            self.large = None;
            let _ = unsafe { PostMessageW(Some(h), WM_SYSCOMMAND, WPARAM(SC_MAXIMIZE as usize), LPARAM(0)) };
        }
        self.later(SETTLED);
    }

    fn uncrown(&mut self) {
        (self.patch, self.large, self.bare) = (None, None, false);
        if std::mem::take(&mut self.crowned) {
            caps::undo(self.target);
        }
    }

    /// The buttons of a program that does not say where they are. Two pictures have to say the same. Whoever calls lays the
    /// patch anew afterwards.
    fn seek(&mut self, place: &Place, picture: impl FnOnce() -> Option<shot::Pixels>) {
        let (Some((ground, _)), Some(patch), Side::Cap { bar }) = (self.ground, &mut self.patch, place.side) else { return };
        if self.sight.about(self.size, ground) && patch.buttons.take().is_some() {
            return self.later(SOON); // until then the patch covers what is looked for
        }
        if !self.front || self.sight.rests() {
            return;
        }
        let Some(p) = picture() else { return };
        let again = self.sight.saw(caps::signs(&p.rgba, p.w as i32, p.h as i32, place.scale));
        if let Some(s) = self.sight.known() {
            let row = Place { side: Side::Right, left: 0, top: place.top + bar + s.top, w: s.wide, h: s.high, edge: 0, ..*place };
            (patch.buttons, patch.ground) = (Some(row), Some(s.ground));
        }
        if again {
            self.later(SOON);
        }
    }

    /// A press on the covered buttons only brings the window. The line above belongs to the strip.
    fn on_patch(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) {
        let (x, y) = (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32);
        let buttons = self.patch.as_ref().zip(self.place).and_then(|(p, strip)| p.places(rect_of(self.target)?, &strip).1);
        if let (Some(Side::Cap { bar }), false) = (self.place.map(|p| p.side), buttons.is_some_and(|b| x >= b.x)) {
            if matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_RBUTTONUP) {
                // Both windows begin at the same place from the left.
                return self.mouse(msg, wp, LPARAM((((bar + y) << 16) | (x & 0xffff)) as isize));
            }
        }
        match msg {
            WM_MOUSEMOVE => {
                if let Ok(pointer) = unsafe { LoadCursorW(None, IDC_ARROW) } {
                    unsafe { SetCursor(Some(pointer)) };
                }
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN if !self.busy() && !self.front => {
                let _ = unsafe { SetForegroundWindow(self.target) };
            }
            WM_XBUTTONUP => self.step(wp),
            _ => {}
        }
    }

    /// The window menu, by the message with which the taskbar asks for it. It is posted: the menu holds only the program.
    fn menu(&self, x: i32, y: i32) {
        const SYSTEM_MENU: u32 = 0x0313;
        if self.is_cap() && !unsafe { IsHungAppWindow(self.target) }.as_bool() {
            let mut p = POINT { x, y };
            let _ = unsafe { ClientToScreen(self.hwnd, &mut p) };
            self.post(SYSTEM_MENU, 0, p);
        }
    }

    /// `frames` changed the title bar. Taken back: the text of Windows is there again at once, so ours goes at once.
    fn dressed(&mut self) {
        if !self.is_cap() && frames::bar_of(sys::raw(self.target)).is_none() && self.dark.take().is_some() {
            self.point(self.over);
        }
        self.later(SETTLED);
    }

    fn renamed(&mut self) {
        if self.dark.is_none() || !self.shown || self.name_waits {
            return; // the next look reads it
        }
        match self.names.go(Instant::now(), NAMES) {
            Some(wait) => {
                self.name_waits = true;
                unsafe { SetTimer(Some(self.hwnd), NAME, wait.as_millis() as u32 + 1, None) };
            }
            None => {
                let _ = unsafe { KillTimer(Some(self.hwnd), NAME) };
                self.title = title_of(self.target);
                self.point(self.over);
            }
        }
    }

    /// `frames` hides the text of Windows only as long as ours can be seen.
    fn tell(&mut self) {
        let on = self.shown && self.written && !self.is_cap();
        if self.told != on {
            self.told = on;
            frames::title_shown(sys::raw(self.target), on);
        }
    }

    /// A window that waits for its dialog takes no press, and so does nothing beside the lights either.
    fn busy(&self) -> bool {
        if unsafe { IsWindowEnabled(self.target) }.as_bool() {
            return false;
        }
        let dialog = unsafe { GetLastActivePopup(self.target) };
        if !dialog.is_invalid() && dialog != self.target {
            let _ = unsafe { SetForegroundWindow(dialog) };
        }
        true
    }

    /// In the pixels the program counts in.
    fn post(&self, msg: u32, what: u32, mut p: POINT) {
        let _ = unsafe { PhysicalToLogicalPointForPerMonitorDPI(Some(self.target), &mut p) };
        let at = LPARAM(((p.y as u16 as u32) << 16 | p.x as u16 as u32) as i32 as isize);
        let _ = unsafe { PostMessageW(Some(self.target), msg, WPARAM(what as usize), at) };
    }

    /// The buttons at the side of the mouse, back and forward: the program hears of them what Windows says when they are pressed on a title bar.
    fn step(&self, wp: WPARAM) {
        const BACK: u32 = 1; // APPCOMMAND_BROWSER_BACKWARD
        const FORWARD: u32 = 2; // APPCOMMAND_BROWSER_FORWARD
        let (h, from) = (self.target, FAPPCOMMAND_MOUSE | if (wp.0 >> 16) as u16 == XBUTTON1 { BACK } else { FORWARD });
        let _ = unsafe { PostMessageW(Some(h), WM_APPCOMMAND, WPARAM(h.0 as usize), LPARAM((from << 16) as isize)) };
    }

    /// A press beside the lights is one on the title bar under them. The program is never sent the press itself: under us
    /// may be its own close button, and many programs go by the place alone. A plain click only brings the window, and what
    /// follows is said in the words of the system menu: move, resize, maximise.
    fn on_bar(&mut self, msg: u32, x: i32, y: i32) {
        let Some(place) = self.place else { return };
        let mut p = POINT { x, y };
        let _ = unsafe { ClientToScreen(self.hwnd, &mut p) };
        if !self.front {
            let _ = unsafe { SetForegroundWindow(self.target) };
        }
        if msg != WM_LBUTTONDOWN {
            return; // a right click does nothing, as on the Mac: posted, it opens no menu and can keep a program waiting
        }
        let edge = self.at_edge(y);
        let (time, near) = unsafe { (GetDoubleClickTime(), (GetSystemMetrics(SM_CXDOUBLECLK), GetSystemMetrics(SM_CYDOUBLECLK))) };
        let now = (unsafe { GetMessageTime() } as u32, p.x, p.y);
        let double = is_double(self.bar_press, now, time, near);
        self.bar_press = (!double).then_some(now); // a third press is a first one again
        if !double {
            self.armed = Some((p.x, p.y, edge));
            unsafe { SetCapture(self.hwnd) };
        } else if place.is_left() {
            self.post(WM_NCLBUTTONDBLCLK, if edge { HTTOP } else { HTCAPTION }, p);
        } else if !edge && self.has()[2] && place.is_cap() {
            self.zoom();
        } else if !edge && self.has()[2] {
            self.post(WM_SYSCOMMAND, if unsafe { IsZoomed(self.target) }.as_bool() { SC_RESTORE } else { SC_MAXIMIZE }, p);
        }
    }

    fn at_edge(&self, y: i32) -> bool {
        self.place.is_some_and(|p| bar_hit(y, !p.kind.zoomed && p.kind.style & WS_THICKFRAME.0 != 0, p.scale) == HTTOP)
    }

    /// The pointer moves with the button down on the bar.
    fn pull(&mut self, x: i32, y: i32) {
        let Some((from_x, from_y, edge)) = self.armed else { return };
        let mut p = POINT { x, y };
        let _ = unsafe { ClientToScreen(self.hwnd, &mut p) };
        let near = unsafe { (GetSystemMetrics(SM_CXDRAG), GetSystemMetrics(SM_CYDRAG)) };
        if !is_drag((from_x, from_y), (p.x, p.y), near) {
            return;
        }
        self.armed = None;
        let _ = unsafe { ReleaseCapture() };
        if self.drag.is_some() {
            return; // it has not even begun with the last one: two of them could not be told apart
        }
        self.watch();
        self.join();
        self.ordered = Some(Instant::now());
        // The low part says that the mouse does it, not the keys, and at which part of the frame.
        self.post(WM_SYSCOMMAND, if edge { SC_SIZE | WMSZ_TOP } else { SC_MOVE | HTCAPTION }, p);
    }

    /// The press came to us, so for the thread of the program no button is down, and a move by the mouse would end before it
    /// begins. With one input for both it sees the button. Never with a program that hangs: it would hold our input too.
    fn join(&mut self) {
        self.part();
        let (us, them) = unsafe { (GetCurrentThreadId(), GetWindowThreadProcessId(self.target, None)) };
        if them != 0 && them != us && !unsafe { IsHungAppWindow(self.target) }.as_bool() && unsafe { AttachThreadInput(us, them, true) }.as_bool() {
            self.joined = Some((us, them));
            // Joining forgets which keys are down.
            let mut keys = [0u8; 256];
            let _ = unsafe { GetKeyboardState(&mut keys) };
            keys[VK_LBUTTON.0 as usize] |= 0x80;
            let _ = unsafe { SetKeyboardState(&keys) };
        }
    }

    fn part(&mut self) {
        if let Some((us, them)) = self.joined.take() {
            let _ = unsafe { AttachThreadInput(us, them, false) };
        }
    }

    fn watch(&mut self) {
        self.drag = Some(Drag::default());
        unsafe { SetTimer(Some(self.hwnd), HOLD, HELD, None) };
    }

    fn hold(&mut self) {
        let h = self.target;
        let hung = unsafe { IsHungAppWindow(h) }.as_bool();
        if hung {
            self.part();
        }
        let step = self.drag.as_mut().map(|d| d.step(button_is_up(), is_moving(h), hung, Instant::now()));
        match step {
            Some(Step::Wait) => {}
            Some(Step::Release) => {
                let mut p = POINT::default();
                let _ = unsafe { GetCursorPos(&mut p) };
                let _ = {
                    let _px = PixelsOf::enter(h);
                    unsafe { ScreenToClient(h, &mut p) }
                };
                let at = LPARAM(((p.y as u16 as u32) << 16 | p.x as u16 as u32) as i32 as isize);
                let _ = unsafe { PostMessageW(Some(h), WM_LBUTTONUP, WPARAM(0), at) };
            }
            Some(Step::Done) | None => self.let_go(),
        }
    }

    fn let_go(&mut self) {
        self.part();
        self.drag = None;
        let _ = unsafe { KillTimer(Some(self.hwnd), HOLD) };
    }

    fn mouse(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) {
        let (x, y) = (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32);
        if matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN) {
            let _ = unsafe { KillTimer(Some(self.hwnd), REST) };
        }
        match msg {
            WM_MOUSEMOVE => {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: self.hwnd,
                    dwHoverTime: 0,
                };
                let _ = unsafe { TrackMouseEvent(&mut track) };
                if wp.0 & 1 == 0 {
                    // The button was let go somewhere else. A window that already moves is looked after by hold().
                    (self.pressed, self.armed) = (None, None);
                } else {
                    self.pull(x, y);
                }
                let under = self.under(x, y).map(|u| u.1);
                let over = under.is_some();
                let edge = !over && self.at_edge(y);
                if let Ok(pointer) = unsafe { LoadCursorW(None, if edge { IDC_SIZENS } else { IDC_ARROW }) } {
                    unsafe { SetCursor(Some(pointer)) };
                }
                self.point(over);
                // Coming with a pressed button is no visit, pressing it there does not end one.
                let green = under == Some(2) && (self.stay.on || wp.0 & 1 == 0);
                self.on_green(green && self.has()[2] && unsafe { IsWindowEnabled(self.target) }.as_bool());
            }
            MOUSE_LEFT => {
                self.point(false);
                self.on_green(false);
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_RBUTTONUP if self.busy() => self.armed = None,
            WM_LBUTTONDOWN => {
                let (at, double_click) = unsafe { (GetMessageTime() as u32, GetDoubleClickTime()) };
                let under = self.under(x, y);
                let press = under.map(|(target, light)| Press { target, light, at });
                self.pressed = press.filter(|_| meant(at, CHANGED.get(), double_click));
                if under.is_none() {
                    return self.on_bar(msg, x, y);
                }
                self.armed = None;
                unsafe { SetCapture(self.hwnd) };
                self.point(self.pressed.is_some());
            }
            WM_LBUTTONUP if self.armed.take().is_some() => {
                let _ = unsafe { ReleaseCapture() }; // a plain click
            }
            WM_XBUTTONUP => self.step(wp),
            WM_RBUTTONDOWN => self.on_bar(msg, x, y),
            WM_RBUTTONUP => self.menu(x, y),
            WM_LBUTTONUP => {
                let _ = unsafe { ReleaseCapture() };
                let (down, up) = (self.pressed.take(), self.under(x, y));
                self.point(up.is_some());
                if let Some(light) = clicked(down, up, CHANGED.get(), unsafe { GetDoubleClickTime() }) {
                    self.click(light);
                }
            }
            _ => {}
        }
    }

    /// The timer runs only while the pointer is on the green button and has not been there long enough.
    fn on_green(&mut self, on: bool) {
        if self.stay.over(on) {
            unsafe { SetTimer(Some(self.hwnd), REST, RESTS, None) };
        } else if !on {
            self.stop_rest();
        }
    }

    fn stop_rest(&mut self) {
        let _ = unsafe { KillTimer(Some(self.hwnd), REST) };
        if self.stay.ended() {
            say(Rest::Off);
        }
    }

    fn rested(&mut self) {
        let _ = unsafe { KillTimer(Some(self.hwnd), REST) };
        if !self.stay.waited() {
            return;
        }
        match self.green() {
            Some(button) => say(Rest::On { hwnd: sys::raw(self.target), button }),
            None => self.stay = Stay::default(),
        }
    }

    /// Where the green button is on the screen.
    fn green(&self) -> Option<Rect> {
        let (p, at) = (self.place.filter(|_| self.shown)?, rect_of(self.hwnd)?);
        let d = p.side.discs(self.width(&p), p.h, p.scale);
        let (x, y, wide) = ((d.x[2] - d.r) as i32, (d.y - d.r) as i32, (d.r * 2.0) as i32);
        Some(Rect { x: at.x + x, y: at.y + y, w: wide, h: wide })
    }

    fn on_event(&mut self, event: u32) {
        match event {
            EVENT_SYSTEM_MINIMIZEEND => self.later(SETTLED),
            // It begins so late that nobody waits for it any more. Moves by the keys must not end here: they were not told by us.
            EVENT_SYSTEM_MOVESIZESTART => {
                if self.ordered.take().is_some_and(|t| t.elapsed() < Duration::from_secs(60)) && self.drag.is_none() {
                    self.watch();
                }
            }
            // The size at the end may come with an animation, and the screen may be another one now.
            EVENT_SYSTEM_MOVESIZEEND => {
                self.ordered = None;
                self.lag = Lag::default();
                self.let_go();
                self.fight.by_hand();
                // Moved or sized by hand: a large window is an ordinary one again.
                if self.large.is_some_and(|l| rect_of(self.target).is_some_and(|r| !l.stands(r))) {
                    self.large = None;
                    caps::forget_large(self.target);
                }
                self.later(SETTLED);
            }
            EVENT_SYSTEM_MINIMIZESTART | EVENT_OBJECT_HIDE | EVENT_OBJECT_CLOAKED => self.hide(),
            EVENT_OBJECT_SHOW | EVENT_OBJECT_UNCLOAKED if !self.shown => {
                self.patience.anew();
                self.later(SETTLED);
            }
            EVENT_OBJECT_LOCATIONCHANGE => self.follow(),
            EVENT_OBJECT_NAMECHANGE => self.renamed(),
            _ => {}
        }
    }

    /// One look after this time. Asked for again before that, it starts anew.
    fn later(&self, ms: u32) {
        unsafe { SetTimer(Some(self.hwnd), LATER, ms, None) };
    }

    fn hide(&mut self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            let _ = KillTimer(Some(self.hwnd), TICK);
            if self.pressed.is_some() || self.armed.take().is_some() {
                let _ = ReleaseCapture();
            }
        }
        (self.shown, self.over, self.pressed, self.lag) = (false, false, None, Lag::default());
        self.on_green(false);
        if let Some(patch) = &mut self.patch {
            patch.hide();
        }
        self.tell();
    }

    /// Everything anew. False: the window is gone.
    fn look(&mut self) -> bool {
        let _ = unsafe { KillTimer(Some(self.hwnd), LATER) };
        let there = sys::is_window(self.target) && sys::window_ids(self.target) == self.ids;
        if there {
            self.look_at(self.target);
        }
        there
    }

    /// `folders` keeps it invisible for a moment. No event tells when that ends, so look again soon, and as often as it takes.
    fn veiled(&mut self) -> bool {
        let veiled = crate::folders::is_veiled(sys::raw(self.target));
        if veiled {
            self.hide();
            self.later(AGAIN);
        }
        veiled
    }

    /// Where are its buttons, which colour is there.
    fn look_at(&mut self, h: HWND) {
        if iconic(h) || frames::fills_screen(h) || frames::high_contrast() {
            return self.hide(); // an event tells when that ends
        }
        if self.veiled() {
            return;
        }
        if !unsafe { IsWindowVisible(h) }.as_bool() || dwm::<u32>(h, DWMWA_CLOAKED).unwrap_or(0) != 0 {
            return self.wait();
        }
        let now = Instant::now();
        let rests = self.patience.rests(now);
        if rests && !self.strips {
            return self.hide();
        }
        let place = match if rests { Err(true) } else { measure(h) } {
            Ok(place) => {
                self.bare = false;
                place
            }
            Err(true) => {
                let more = !rests && self.patience.none(self.place.is_some(), now);
                // A program that is still starting may show its buttons a little later.
                let bare = if self.strips && (self.bare || !more) { bare(h) } else { None };
                self.bare = bare.is_some();
                let Some(place) = bare else {
                    if more {
                        self.later(AGAIN);
                    }
                    return self.hide();
                };
                place
            }
            Err(false) => return self.wait(),
        };
        let bare = self.bare;
        let Some(place) = self.crown(h, place) else { return self.later(SETTLED) };
        if place.is_cap() {
            return self.show_strip(h, place);
        }
        if bare {
            return self.hide(); // no strip for it, and no buttons
        }
        let Some(window) = rect_of(h) else { return self.hide() };
        let Some(place) = widened(place, window) else { return self.hide() };
        let coloured = frames::bar_of(sys::raw(h)).filter(|_| place.is_left());
        // Where both pieces meet nothing of the title of Windows can be seen, whoever coloured the bar.
        self.dark = coloured.or_else(|| place.side.meets(place.on(window).w).then(|| frames::is_dark(h, true)));
        if self.dark.is_some() {
            self.title = title_of(h);
        }
        let should = || {
            let dark = self.dark.unwrap_or_else(|| frames::is_dark(h, true));
            let [_, r, g, b] = frames::bar_colour(dark).to_be_bytes();
            place.is_left().then_some(([r, g, b], true))
        };
        self.ground = ground_for(self.colour_now(&place), self.ground, should(), self.stale, coloured.is_some());
        (self.place, self.stale) = (Some(place), false);
        self.patience.anew();
        if self.ground.is_some() { self.show() } else { self.hide() } // no colour: wait until it comes to the front
    }

    fn show_strip(&mut self, h: HWND, place: Place) {
        self.place = Some(place);
        let [_, r, g, b] = frames::bar_colour(frames::is_dark(h, false)).to_be_bytes();
        // Never seen yet: a plain bar until the window comes to the front, better than a window without buttons.
        let ground = self.colour_now(&place).or(self.ground).unwrap_or(([r, g, b], true));
        (self.ground, self.dark, self.title) = (Some(ground), Some(caps::is_dark(ground.0)), title_of(h));
        self.stale = false;
        if !self.bare {
            self.patience.anew();
        }
        self.show();
        self.lay_patch(&place);
    }

    /// Everything on the patch anew: the colours, and buttons that are only seen.
    fn lay_patch(&mut self, place: &Place) {
        let h = self.target;
        if self.shown && self.bare {
            self.seek(place, || corner_of(h, place));
        }
        let (bare, shown, front) = (self.bare, self.shown, self.front);
        if let (Some(patch), Some((ground, _)), true) = (&mut self.patch, self.ground, shown) {
            if !bare {
                patch.look(h);
            }
            patch.lay(h, place, ground, front);
        }
    }

    /// What is on the screen beside the buttons. In a bar that `frames` has coloured a mixture can only be the title.
    fn colour_now(&self, place: &Place) -> Option<(Rgb, bool)> {
        let window = rect_of(self.target)?;
        let buttons = self.patch.as_ref().and_then(|p| p.buttons).map(|b| b.on(window));
        sample(self.target, place.on(window), place, buttons).filter(|(_, calm)| *calm || self.dark.is_none() || place.is_cap())
    }

    /// No lights for now. A few more looks, a second apart, then only events bring them back.
    fn wait(&mut self) {
        self.hide();
        if self.patience.silent() {
            self.later(AGAIN);
        }
    }

    /// True when the title bar has another colour than before.
    fn tick(&mut self) -> bool {
        if !self.front || !self.shown {
            let _ = unsafe { KillTimer(Some(self.hwnd), TICK) };
            return false;
        }
        if self.veiled() {
            return false;
        }
        let (Some(place), Some((old, calm))) = (self.place, self.ground) else { return false };
        if nobody_there() {
            return false;
        }
        if place.is_cap() {
            caps::no_edge(self.target);
            self.lay_patch(&place);
        }
        let Some(new) = self.colour_now(&place) else { return false };
        let same = new.1 == calm && new.0.iter().zip(old).all(|(a, b)| a.abs_diff(b) <= 2);
        if !same {
            self.ground = Some(new);
            if place.is_cap() {
                self.dark = Some(caps::is_dark(new.0));
            }
            self.point(self.over);
        }
        !same
    }

    /// The target moved, or something about it changed.
    fn follow(&mut self) {
        let h = self.target;
        let (Some(place), true) = (self.place, self.shown) else { return self.later(SETTLED) };
        if self.veiled() {
            return;
        }
        let Some(r) = rect_of(h) else { return self.hide() };
        // Maximised, restored, another screen, full screen: the buttons are elsewhere, and Windows animates the change.
        let resized = self.size != (r.w, r.h);
        if iconic(h) || kind(h) != place.kind || (resized && frames::fills_screen(h)) {
            self.hide();
            return self.later(if self.strips && !place.is_left() { SOON } else { SETTLED });
        }
        self.size = (r.w, r.h);
        if place.is_cap() {
            self.still_large();
            // It was put to the upper edge, or a large one somewhere else. What to do about it is said by the next look.
            let scene = caps::scene(h, place.scale, self.steered());
            match scene.filter(|s| matches!(caps::plan(s, self.large), caps::Plan::Stay { .. })) {
                Some(s) => caps::keep(h, &s),
                None => return self.later(SOON),
            }
        }
        let at = place.on(r);
        if self.stay.on && rect_of(self.hwnd).is_none_or(|o| (o.x, o.y, o.w) != (at.x, at.y, at.w)) {
            self.on_green(false); // the button goes away from under the pointer
        }
        let done = self.put(at) && (!resized || self.draw()) && self.raise();
        if let (Some(patch), Some((ground, _))) = (self.patch.as_mut().filter(|p| p.shown), self.ground) {
            if resized {
                patch.lay(h, &place, ground, self.front);
            } else {
                put_at(patch.hwnd, patch.places(r, &place).0);
            }
        }
        let moved_on = rect_of(h).is_none_or(|now| place.on(now) != at);
        // A strip that trails a little is better than a window that loses its title bar in the hand.
        if !done || (!place.is_cap() && self.lag.too_far(moved_on)) {
            self.hide();
            self.later(SETTLED); // comes back when the window rests
        }
    }

    fn show(&mut self) {
        let (Some(place), Some(r)) = (self.place, rect_of(self.target)) else { return self.hide() };
        self.size = (r.w, r.h);
        // In its place among the windows before it is seen, so that it never flashes above one that covers the target.
        if !self.put(place.on(r)) || !self.draw() || !self.raise() {
            return self.hide();
        }
        if !self.shown {
            let _ = unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
            self.shown = true;
            if !self.raise() {
                return self.hide();
            }
            self.tell();
        }
        if self.front {
            unsafe { SetTimer(Some(self.hwnd), TICK, WATCH, None) };
        }
    }

    fn put(&self, at: Rect) -> bool {
        put_at(self.hwnd, at)
    }

    /// Right above the target and under everything that is above it. A strip goes right behind it, with the patch above.
    fn raise(&self) -> bool {
        if !self.is_cap() {
            return raise_above(self.target, self.hwnd, self.front);
        }
        let patch = self.patch.as_ref().filter(|p| p.shown);
        lower_below(self.target, self.hwnd) && patch.is_none_or(|p| raise_above(self.target, p.hwnd, self.front))
    }

    fn has(&self) -> [bool; 3] {
        let (style, class) = (style(self.target), unsafe { GetClassLongPtrW(self.target, GCL_STYLE) } as u32);
        [class & CS_NOCLOSE.0 == 0, style & WS_MINIMIZEBOX.0 != 0, style & WS_MAXIMIZEBOX.0 != 0]
    }

    /// The target and its light under a point of the overlay.
    fn under(&self, x: i32, y: i32) -> Option<(i64, usize)> {
        let p = self.place?;
        let w = self.width(&p);
        let light = if p.is_cap() { light_in(&p.side.discs(w, p.h, p.scale), x, y, p.scale) } else { light_at(x, y, w, p.h, p.scale, p.is_left()) };
        Some((sys::raw(self.target), light?))
    }

    fn width(&self, place: &Place) -> i32 {
        place.on(Rect { x: 0, y: 0, w: self.size.0, h: self.size.1 }).w
    }

    fn point(&mut self, over: bool) {
        self.over = over;
        if self.shown && !self.draw() {
            self.hide();
        }
    }

    /// Draws what is not on the screen yet. False when Windows refuses.
    fn draw(&mut self) -> bool {
        let (Some(p), Some((ground, calm))) = (self.place, self.ground) else { return false };
        let (zoomed, w) = (p.kind.zoomed, self.width(&p));
        let meets = p.side.meets(w);
        if p.is_left() && meets != self.dark.is_some() && frames::bar_of(sys::raw(self.target)).is_none() {
            // The window became so small, or larger again, and the title of Windows with it.
            self.dark = meets.then(|| frames::is_dark(self.target, true));
            if meets {
                self.title = title_of(self.target);
            }
        }
        let look = Look {
            ground,
            calm: calm || p.side != Side::Right, // the buttons of Windows must go, whatever is behind them
            corner: !zoomed,
            edge: p.edge,
            has: self.has(),
            signs: self.over,
            pressed: self.pressed.map(|p| p.light),
            zoomed: zoomed || self.large.is_some(),
            front: self.front,
            side: p.side,
        };
        let title = if self.dark.is_some() { self.title.clone() } else { String::new() };
        let line = p.is_cap() && !calm;
        let new = Some((look, w, p.h, p.scale, self.dark, title, line));
        if self.painted == new {
            self.tell();
            return true;
        }
        let mut picture = paint(w, p.h, &look, p.scale);
        self.written = false;
        let bar = match p.side {
            Side::Left { cover, .. } => Some((cover, p.h)),
            Side::Cap { bar } => Some((0, bar)),
            Side::Right => None,
        };
        if let (Some(dark), Some((cover, high))) = (self.dark, bar) {
            let from = title_from(&p.side.discs(w, p.h, p.scale), p.scale);
            if line {
                caps::hairline(&mut picture, w, high, p.scale, dark);
            }
            if let Some(line) = write_title(&self.title, w, high, (from, cover), p.scale) {
                lay(&mut picture, w, &line, ink(ground, self.front));
                self.written = true;
            }
        }
        let done = put_picture(self.hwnd, w, p.h, &picture);
        self.painted = if done { new } else { None };
        self.written &= done;
        self.tell();
        done
    }

    fn click(&mut self, light: usize) {
        let h = self.target;
        // A window that waits for its dialog takes no clicks.
        if !unsafe { IsWindowEnabled(h) }.as_bool() || !self.has()[light] {
            return;
        }
        if light == 2 && self.is_cap() {
            CHANGED.set(unsafe { GetTickCount() });
            return self.zoom();
        }
        let command = match light {
            0 => SC_CLOSE,
            1 => SC_MINIMIZE,
            _ if unsafe { IsZoomed(h) }.as_bool() => SC_RESTORE,
            _ => SC_MAXIMIZE,
        };
        let _ = unsafe { PostMessageW(Some(h), WM_SYSCOMMAND, WPARAM(command as usize), LPARAM(0)) };
        CHANGED.set(unsafe { GetTickCount() });
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.part();
        self.uncrown();
        self.shown = false;
        self.tell();
        self.on_green(false);
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

fn put_at(hwnd: HWND, at: Rect) -> bool {
    unsafe { SetWindowPos(hwnd, None, at.x, at.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) }.is_ok()
}

/// False: Windows refused. Nobody may go behind a window of a program with more rights.
fn put_behind(hwnd: HWND, after: HWND) -> bool {
    unsafe { SetWindowPos(hwnd, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) }.is_ok()
}
/// The place behind which to go: the first of `above`, from the target upwards, that `goes`. One that refuses is passed only when
/// nobody sees it. `end`: the place when there is none above. None: one that can be seen refuses, and over that one ours must not come.
pub(crate) fn first_that_goes<W: Copy>(above: impl Iterator<Item = W>, end: Option<W>, goes: impl Fn(W) -> bool, unseen: impl Fn(W) -> bool) -> Option<W> {
    for w in above {
        if goes(w) { return Some(w); }
        if !unseen(w) { return None; }
    }
    end.filter(|w| goes(*w))
}

/// `ours` right above the target and under everything that is above it.
fn raise_above(h: HWND, ours: HWND, front: bool) -> bool {
    let top = topmost(h);
    let above = unsafe { GetWindow(h, GW_HWNDPREV) }.ok();
    if above == Some(ours) && topmost(ours) == top {
        return true;
    }
    // Behind a top-most window we could become one too.
    let others = std::iter::successors(above, |w| unsafe { GetWindow(*w, GW_HWNDPREV) }.ok()).take(60).take_while(|w| topmost(*w) == top);
    // When ours comes next after some that refuse, it stands there already.
    first_that_goes(others, Some(if top { HWND_TOPMOST } else { HWND_TOP }), |w| w == ours || put_behind(ours, w), unseen);
    if !is_right_above(h, ours) && front {
        // Windows may refuse HWND_TOP to a program that is not in front. This way is always open.
        put_behind(ours, HWND_TOPMOST);
        if !top {
            put_behind(ours, HWND_NOTOPMOST);
        }
    }
    is_right_above(h, ours)
}

/// `ours` right behind the target.
fn lower_below(h: HWND, ours: HWND) -> bool {
    if !is_right_below(h, ours) {
        put_behind(ours, h);
    }
    is_right_below(h, ours)
}

fn put_picture(window: HWND, w: i32, h: i32, bgra: &[u8]) -> bool {
    if w <= 0 || h <= 0 || bgra.len() != w as usize * h as usize * 4 {
        return false;
    }
    let info = picture_info(w, h);
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    let (size, from) = (SIZE { cx: w, cy: h }, POINT::default());
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return false;
        }
        let mut bits = core::ptr::null_mut();
        let mut done = false;
        if let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            let old = SelectObject(dc, bitmap.into());
            if !bits.is_null() {
                let _ = GdiFlush();
                // SAFETY: the bitmap has 32 bits for each pixel, as many bytes as checked above.
                core::ptr::copy_nonoverlapping(bgra.as_ptr(), bits.cast::<u8>(), bgra.len());
                done = UpdateLayeredWindow(window, None, None, Some(&size), Some(dc), Some(&from), COLORREF(0), Some(&blend), ULW_ALPHA).is_ok();
            }
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap.into());
        }
        let _ = DeleteDC(dc);
        done
    }
}

// ---------------------------------------------------------------- start and stop

/// Takes the overlays off the screen and removes the hooks, on the thread that made them.
struct Guard;
impl Drop for Guard {
    fn drop(&mut self) {
        // Taken out first: destroying the window calls on_message.
        let crew = CREW.try_with(|c| c.try_borrow_mut().ok().and_then(|mut c| c.take())).ok().flatten();
        drop(crew);
    }
}

/// The lights are there as long as this lives.
pub struct Lights { stop: pump::Stop }
impl Drop for Lights {
    fn drop(&mut self) {
        (self.stop)()
    }
}

/// `only`: stay on this one window, which may be ours, instead of all app windows.
pub fn start(only: Option<i64>) -> Result<Lights, String> {
    start_with(only, false)
}

/// `strips`: programs that draw their own title bar get a strip above their window. They are changed for that, so somebody
/// must be there who calls `caps::restore()` should this program end without dropping the lights.
pub fn start_with(only: Option<i64>, strips: bool) -> Result<Lights, String> {
    let stop = pump::spawn("mac_into_pc lights", move || {
        let only = only.map(sys::hwnd);
        if only.is_some_and(|h| !sys::is_window(h)) {
            return Err("That window is gone.".into());
        }
        let crew = Crew::new(only)?;
        CREW.set(Some(if strips { crew.with_strips() } else { crew }));
        Ok(Guard)
    })?;
    Ok(Lights { stop })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Rect = Rect { x: 100, y: 50, w: 800, h: 600 };
    const LOOK: Look =
        Look { ground: [32, 32, 32], calm: true, corner: true, edge: 0, has: [true; 3], signs: false, pressed: None, zoomed: false, front: true, side: Side::Right };

    /// A title bar whose three buttons are `each` wide, `h` high, `beside` from the right, with an edge for resizing.
    fn bar(each: i32, h: i32, beside: i32, edge: i32) -> impl FnMut(i32, i32) -> Option<u32> {
        move |x, y| {
            let (from_right, down) = (FRAME.x + FRAME.w - 1 - x - beside, y - FRAME.y);
            Some(match (from_right, down) {
                (_, d) if d < edge => HTTOP,
                (_, d) if d >= h => HTCLIENT,
                (r, _) if r < 0 => HTRIGHT,
                (r, _) if r < each => HTCLOSE,
                (r, _) if r < each * 2 => HTMAXBUTTON,
                (r, _) if r < each * 3 => HTMINBUTTON,
                _ => HTCAPTION,
            })
        }
    }

    #[test]
    fn finds_three_buttons_to_the_pixel() {
        for (each, h, beside, edge, scale) in [(46, 32, 0, 0, 1.0), (46, 40, 3, 5, 1.0), (69, 48, 0, 7, 1.5), (92, 64, 2, 8, 2.0)] {
            let area = Rect { x: 900 - beside - each * 3, y: 50, w: each * 3, h };
            assert_eq!(find(FRAME, scale, &mut bar(each, h, beside, edge)), Found::Buttons { area, seen: [true; 3] }, "{each} at {scale}");
        }
    }

    #[test]
    fn asks_a_window_without_buttons_only_a_few_times() {
        let mut asked = 0;
        let found = find(FRAME, 1.0, &mut |_, _| {
            asked += 1;
            Some(HTCLIENT)
        });
        assert_eq!(found, Found::Nothing);
        assert!(asked < 45, "{asked}");
        assert_eq!(find(Rect { w: 0, h: 0, ..FRAME }, 1.0, &mut |_, _| Some(HTCLOSE)), Found::Nothing);
    }

    #[test]
    fn a_dialog_has_only_close_and_help_is_never_covered() {
        let mut dialog = |x: i32, y: i32| Some(if x >= 854 && y < 82 { HTCLOSE } else { HTCAPTION });
        assert_eq!(find(FRAME, 1.0, &mut dialog), Found::Buttons { area: Rect { x: 854, y: 50, w: 46, h: 32 }, seen: [true, false, false] });
        let mut help = |x: i32, _: i32| Some(if x >= 854 { HTCLOSE } else if x >= 808 { HTHELP } else { HTCAPTION });
        assert_eq!(find(FRAME, 1.0, &mut help), Found::Nothing);
    }

    #[test]
    fn silence_is_not_the_same_as_no_buttons() {
        assert_eq!(find(FRAME, 1.0, &mut |_, _| None), Found::NoAnswer);
        let (mut left, mut bar) = (20, bar(46, 32, 0, 0));
        let mut tired = |x: i32, y: i32| {
            left -= 1;
            if left > 0 { bar(x, y) } else { None }
        };
        assert_eq!(find(FRAME, 1.0, &mut tired), Found::NoAnswer);
    }

    #[test]
    fn a_whole_window_of_buttons_is_no_title_bar() {
        assert_eq!(find(FRAME, 1.0, &mut |_, _| Some(HTCLOSE)), Found::Nothing);
    }

    #[test]
    fn the_colour_beside_the_buttons() {
        let mut calm = vec![[243, 243, 243]; 18];
        calm.extend([[20, 20, 20]; 6]); // a sign under some of the places
        assert_eq!(ground_of(&calm), Some(([243, 243, 243], true)));
        let picture: Vec<Rgb> = (0..24).map(|n| [n * 10, 100, 200]).collect();
        assert_eq!(ground_of(&picture), Some(([115, 100, 200], false)));
        assert_eq!(ground_of(&[]), None);
    }

    #[test]
    fn three_late_moves_in_a_row_are_too_many() {
        let mut lag = Lag::default();
        assert!(!lag.too_far(true) && !lag.too_far(true) && !lag.too_far(false));
        assert!(!lag.too_far(true) && !lag.too_far(true) && lag.too_far(true));
    }

    #[test]
    fn a_press_counts_only_well_after_the_window_changed() {
        // The second one is just before the clock starts again.
        for changed in [10_000, u32::MAX - 100, 0] {
            let after = |ms: u32| meant(changed.wrapping_add(ms), changed, 500);
            assert!(!after(0) && !after(499) && after(500) && after(60_000), "{changed}");
            assert!(after(40 * 24 * 3_600_000), "the same window for 40 days");
            assert!(!meant(changed.wrapping_sub(1), changed, 500) && !meant(changed.wrapping_sub(5_000), changed, 500), "{changed}");
        }
    }

    #[test]
    fn down_and_up_must_be_on_the_same_light_of_the_same_window() {
        let down = Some(Press { target: 7, light: 0, at: 200 });
        let long_ago = 200u32.wrapping_sub(5_000); // on the other side of 2^32
        assert_eq!(clicked(down, Some((7, 0)), long_ago, 500), Some(0));
        assert_eq!(clicked(down, Some((7, 1)), long_ago, 500), None);
        assert_eq!(clicked(down, Some((8, 0)), long_ago, 500), None);
        assert_eq!(clicked(down, None, long_ago, 500), None);
        assert_eq!(clicked(None, Some((7, 0)), long_ago, 500), None);
        // Another window came to the front after the press, or just before it.
        assert_eq!(clicked(down, Some((7, 0)), 250, 500), None);
        assert_eq!(clicked(down, Some((7, 0)), 200u32.wrapping_sub(300), 500), None);
    }

    /// Red, green, blue, alpha.
    fn pixel(p: &[u8], w: i32, x: i32, y: i32) -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [p[i + 2], p[i + 1], p[i], p[i + 3]]
    }

    /// Between the two colours of a button, and not see-through.
    fn is_drop([r, g, b, a]: [u8; 4], [top, bottom]: [Rgb; 2]) -> bool {
        a == 255 && [r, g, b].into_iter().zip(top.into_iter().zip(bottom)).all(|(v, (t, b))| (t.min(b)..=t.max(b)).contains(&v))
    }

    #[test]
    fn a_rest_on_the_green_button_is_told_once_and_its_end_too() {
        let mut s = Stay::default();
        assert!(!s.over(false) && s.over(true), "it comes, the time begins");
        assert!(!s.over(true), "moving on it does not begin it anew");
        assert!(s.waited() && !s.over(true) && !s.over(false), "told, and it goes");
        assert!(s.ended() && !s.ended(), "its end once");
        assert!(s.over(true) && !s.over(false) && !s.waited() && !s.ended(), "gone before the time was over: nothing is told");
    }

    #[test]
    fn a_press_on_the_green_button_does_not_hide_that_the_pointer_leaves_it() {
        let _px = sys::PhysicalPixels::enter();
        let h = hidden_window(WS_OVERLAPPEDWINDOW);
        let heard = std::sync::Arc::new(Mutex::new(Vec::new()));
        let all = heard.clone();
        on_rest(move |what| all.lock().unwrap().push(what));
        let said = || std::mem::take(&mut *heard.lock().unwrap());
        for right in [true, false] {
            let mut o = pretend(h, right);
            let p = o.place.expect("measured");
            o.hwnd = h; // only for a place on the screen
            let d = p.side.discs(o.width(&p), p.h, p.scale);
            let (x, y) = (d.x[2] as i32, d.y as i32);
            assert_eq!(o.under(x, y).map(|u| u.1), Some(2));
            let rests = |o: &mut Overlay| {
                o.shown = true;
                o.rested();
                o.shown = false;
            };
            // It rests, presses, trembles, lets go, stays and leaves.
            o.mouse(WM_MOUSEMOVE, WPARAM(0), at(x, y));
            rests(&mut o);
            let told = said();
            let [Rest::On { hwnd, button }] = told[..] else { panic!("{told:?}") };
            let (mid, place) = ((button.x + button.w / 2, button.y + button.h / 2), rect_of(h).expect("a place"));
            assert!(hwnd == sys::raw(h) && (mid.0 - place.x - x).abs() < 2 && (mid.1 - place.y - y).abs() < 2, "{button:?} {place:?} {x} {y}");
            o.mouse(WM_LBUTTONDOWN, WPARAM(1), at(x, y));
            o.mouse(WM_MOUSEMOVE, WPARAM(1), at(x + 1, y));
            o.pressed = None; // the click itself is not what this is about
            o.mouse(WM_LBUTTONUP, WPARAM(0), at(x + 1, y));
            o.mouse(WM_MOUSEMOVE, WPARAM(0), at(x, y));
            assert_eq!(said(), [], "still the same visit");
            o.mouse(MOUSE_LEFT, WPARAM(0), at(0, 0));
            assert_eq!(said(), [Rest::Off], "right {right}");
            // To the yellow one is away as well. Coming with a pressed button is no visit.
            o.mouse(WM_MOUSEMOVE, WPARAM(0), at(x, y));
            rests(&mut o);
            o.mouse(WM_MOUSEMOVE, WPARAM(0), at(d.x[1] as i32, y));
            assert!(matches!(said()[..], [Rest::On { .. }, Rest::Off]));
            o.mouse(WM_MOUSEMOVE, WPARAM(1), at(x, y));
            assert!(!o.stay.on);
            o.mouse(MOUSE_LEFT, WPARAM(0), at(0, 0));
            assert_eq!(said(), []);
            o.hwnd = HWND::default();
        }
        *HEAR.lock().unwrap() = None;
        let _ = unsafe { DestroyWindow(h) };
    }

    #[test]
    fn a_dark_ground_makes_the_edge_shine_and_a_light_one_makes_it_dark() {
        let bright = |c: [f32; 3]| c.iter().sum::<f32>() / 3.0;
        for (dark, ground) in [(true, [30.0; 3]), (false, [255.0; 3])] {
            for drop in std::iter::once(None).chain(DROPS[dark as usize].map(Some)) {
                let edge = |x: f32, y: f32| bright(glass(drop, ground, dark, (x, y), 1.0)) - bright(glass(drop, ground, dark, (x, y), 0.0));
                let (above, beside) = (edge(0.0, -0.95), edge(0.95, 0.0));
                assert!(if dark { above > 20.0 && above > 3.0 * beside } else { beside < -20.0 && beside < 3.0 * above }, "{dark} {drop:?}: {above} {beside}");
            }
            let grey = bright(glass(None, ground, dark, (0.0, 0.0), 0.0));
            assert!((grey - ground[0]).abs() > 8.0, "a grey one can be seen on its bar");
        }
    }

    #[test]
    fn red_yellow_green_from_the_left_on_the_ground_colour() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let (w, h) = ((138.0 * scale) as i32, (32.0 * scale) as i32);
            let (p, d) = (paint(w, h, &LOOK, scale), discs(w, h, scale, false));
            assert_eq!(p.len(), (w * h * 4) as usize);
            for (x, drop) in d.x.into_iter().zip(DROPS[1]) {
                assert!(is_drop(pixel(&p, w, x as i32, d.y as i32), drop));
            }
            assert_eq!(pixel(&p, w, 2, h - 2), [32, 32, 32, 255]);
            assert_eq!(pixel(&p, w, w - 1, 0)[3], 0, "the round corner of the window stays free");
            assert!(p.as_chunks::<4>().0.iter().all(|c| c[..3].iter().all(|&v| v <= c[3])), "premultiplied");
        }
    }

    /// Measured on the Mac: the average of each button of a dark window in front. The green of a light one is far too yellow there.
    #[test]
    fn a_dark_window_has_its_own_colours() {
        let mac: [[f32; 3]; 3] = [[234.0, 104.0, 106.0], [239.0, 204.0, 76.0], [104.0, 195.0, 102.0]];
        let off = |ground: Rgb| {
            let (w, h) = (276, 64);
            let (p, d) = (paint(w, h, &Look { ground, ..LOOK }, 2.0), discs(w, h, 2.0, false));
            [0, 1, 2].map(|i| {
                let inside: Vec<[u8; 4]> = (0..w * h).map(|n| (n % w, n / w)).filter(|&(x, y)| (x as f32 + 0.5 - d.x[i]).hypot(y as f32 + 0.5 - d.y) < d.r * 0.85).map(|(x, y)| pixel(&p, w, x, y)).collect();
                (0..3).map(|c| (inside.iter().map(|p| p[c] as f32).sum::<f32>() / inside.len() as f32 - mac[i][c]).abs()).fold(0.0, f32::max)
            })
        };
        let (dark, light) = (off([30; 3]), off([255; 3]));
        assert!(dark.iter().all(|&o| o < 10.0), "{dark:?}");
        assert!(light[2] > 25.0, "{light:?}");
    }

    #[test]
    fn missing_buttons_are_grey_and_the_capsule_keeps_clicks() {
        let look = Look { has: [true, false, false], calm: false, signs: true, ..LOOK };
        let (w, h) = (138, 32);
        let (p, d) = (paint(w, h, &look, 1.0), discs(w, h, 1.0, false));
        let [r, g, b, a] = pixel(&p, w, d.x[1] as i32, d.y as i32);
        assert!(r == g && g == b && a == 255 && r > 60);
        assert_eq!(pixel(&p, w, 0, 0), [0, 0, 0, 1]);
        assert_eq!(pixel(&p, w, 20, 16), [32, 32, 32, 255]);
    }

    #[test]
    fn every_light_answers_where_it_is_drawn() {
        for (w, h, scale) in [(138, 32, 1.0), (80, 31, 1.0), (207, 48, 1.5), (150, 60, 2.0)] {
            let d = discs(w, h, scale, false);
            assert!(d.x[0] - d.r >= 0.0 && d.x[2] + d.r <= w as f32 && d.y - d.r >= 0.0, "{w} x {h}");
            for i in 0..3 {
                assert_eq!(light_at(d.x[i] as i32, d.y as i32, w, h, scale, false), Some(i));
            }
            assert_eq!(light_at(0, 0, w, h, scale, false), None);
        }
        assert_eq!(light_at(10, 16, 138, 32, 1.0, false), None);
    }

    const LEFT: Side = Side::Left { lights: 85, cover: 138 };

    #[test]
    fn all_three_buttons_are_covered_whatever_the_sources_say() {
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let px = |n: f32| (n * scale).round() as i32;
            let frame = Rect { x: -300, y: 40, w: px(900.0), h: px(500.0) };
            let right = frame.x + frame.w;
            let part = |from: f32, to: f32| Rect { x: right - px(from), y: 40, w: px(from) - px(to), h: px(32.0) };
            let buttons = part(138.0, 0.0);
            let close = Some((part(46.0, 0.0), [true, false, false]));
            let two = Some((part(92.0, 0.0), [true, false, true]));
            let only_maximise = Some((part(92.0, 46.0), [false, false, true]));
            let narrow = Some(part(92.0, 0.0));
            let nonsense = Some(Rect { x: 0, y: 0, w: 0, h: 0 });
            for hits in [None, close, two, only_maximise] {
                for told in [None, narrow, nonsense, Some(buttons)] {
                    let a = cover(frame, hits, told, true, scale);
                    assert!(a.x <= buttons.x && a.x + a.w == right, "{scale} {hits:?} {told:?}: {a:?}");
                    assert!(a.w <= px(138.0) + 3 && (a.h - px(32.0)).abs() <= 1, "{scale} {hits:?} {told:?}: {a:?}");
                }
            }
            // The window knows best when all three answer, also when they are small.
            let small = Rect { x: right - px(90.0), y: 44, w: px(90.0), h: px(28.0) };
            assert_eq!(cover(frame, Some((small, [true; 3])), Some(buttons), true, scale), small);
            // Wide buttons of which only maximise answers.
            let wide = cover(frame, Some((part(120.0, 60.0), [false, false, true])), None, true, scale);
            assert!(wide.x <= right - px(180.0) + 1, "{wide:?}");
            // A dialog has only one, and a window smaller than its buttons is not left.
            assert!(cover(frame, None, None, false, scale).w <= px(46.0) + 1);
            let tiny = Rect { w: px(100.0), ..frame };
            assert_eq!(cover(tiny, None, None, true, scale).x, tiny.x);
        }
    }

    #[test]
    fn programs_that_answer_for_one_button_only_are_found() {
        let mut one = |x: i32, y: i32| Some(if y < 82 && (808..854).contains(&x) { HTMAXBUTTON } else { HTCLIENT });
        let area = Rect { x: 808, y: 50, w: 46, h: 32 };
        assert_eq!(find(FRAME, 1.0, &mut one), Found::Buttons { area, seen: [false, false, true] });
        assert_eq!(cover(FRAME, Some((area, [false, false, true])), None, true, 1.0), Rect { x: 762, y: 50, w: 138, h: 32 });
    }

    #[test]
    fn the_left_side_needs_room_and_grows_with_the_window() {
        let kind = Kind { dpi: 96, zoomed: false, style: 0 };
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let cover = (138.0 * scale) as i32;
            let Side::Left { lights, cover: c } = side_of((600.0 * scale) as i32, cover, scale) else { panic!("room enough") };
            assert!(c == cover && lights >= least_width(scale));
            // Also where the two pieces meet, as long as the lights themselves have room.
            for strip in [lights + cover - 1, cover, least_width(scale)] {
                assert_eq!(side_of(strip, cover, scale), Side::Left { lights, cover }, "{strip} at {scale}");
            }
            assert_eq!(side_of(least_width(scale) - 1, cover, scale), Side::Right);
        }
        let p = Place { kind, side: LEFT, left: 8, right: 8, top: 1, w: 138, h: 30, scale: 1.0, edge: 1 };
        assert_eq!(p.on(FRAME), Rect { x: 108, y: 51, w: 784, h: 30 });
        assert_eq!(p.on(Rect { w: 1000, ..FRAME }), Rect { x: 108, y: 51, w: 984, h: 30 });
        let p = Place { side: Side::Right, ..p };
        assert_eq!(p.on(FRAME), Rect { x: 754, y: 51, w: 138, h: 30 });
    }

    #[test]
    fn in_a_small_window_the_lights_stand_at_the_left_and_nothing_of_windows_is_left() {
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let px = |n: f32| (n * scale).round() as i32;
            for (strip, cover) in [(80.0, 46.0), (110.0, 46.0), (118.0, 138.0), (150.0, 138.0), (222.0, 138.0)] {
                let (w, h, side) = (px(strip), px(30.0), side_of(px(strip), px(cover), scale));
                assert!(matches!(side, Side::Left { .. }), "{strip} at {scale}: {side:?}");
                let (p, d) = (paint(w, h, &Look { side, corner: false, ..LOOK }, scale), discs(w, h, scale, true));
                assert!((0..w * h).all(|i| p[i as usize * 4 + 3] == 255), "{strip} at {scale}: a button of Windows can be seen or pressed");
                assert!(d.x[0] - d.r >= 0.0 && d.x[2] + d.r <= w as f32 && d.x[1] < w as f32 / 2.0 + 1.0);
                for i in 0..3 {
                    assert!(is_drop(pixel(&p, w, d.x[i] as i32, d.y as i32), DROPS[1][i]), "{strip} at {scale}: {i}");
                    assert_eq!(light_at(d.x[i] as i32, d.y as i32, w, h, scale, true), Some(i));
                }
                // The title is cut or left out, never on the lights.
                let from = title_from(&d, scale);
                assert!(title_place(w, from, px(cover), px(200.0), scale).is_none_or(|(x, wide)| x as f32 > d.x[2] + d.r && x + wide < w));
            }
        }
        // Hidden windows as Windows makes them: with three buttons, with one, and one that grows afterwards.
        let _px = sys::PhysicalPixels::enter();
        let three = WS_OVERLAPPEDWINDOW;
        for (style, wide) in [(three, 100), (three, 160), (three, 220), (WS_POPUP | WS_CAPTION | WS_SYSMENU, 110)] {
            let h = hidden_window(style);
            let scale = unsafe { GetDpiForWindow(h) }.max(96) as f32 / 96.0;
            let _ = unsafe { SetWindowPos(h, None, 50, 50, (wide as f32 * scale) as i32, 300, SWP_NOZORDER | SWP_NOACTIVATE) };
            let place = measure(h);
            let _ = unsafe { DestroyWindow(h) };
            let Ok(Place { side: Side::Left { cover, .. }, .. }) = place else { panic!("{wide}: {place:?}") };
            assert!(style != three || cover as f32 >= 130.0 * scale, "{wide}: all three when it grows: {place:?}");
        }
    }

    #[test]
    fn at_the_left_the_middle_stays_empty_and_the_right_is_covered() {
        let look = Look { side: LEFT, ..LOOK };
        let (w, h) = (600, 30);
        let (p, d) = (paint(w, h, &look, 1.0), discs(w, h, 1.0, true));
        assert!(is_drop(pixel(&p, w, d.x[0] as i32, d.y as i32), DROPS[1][0]));
        assert!(d.x[0] - d.r == 8.0 && d.x[2] + d.r < 76.0);
        assert!((85..462).all(|x| (0..h).all(|y| pixel(&p, w, x, y) == [0; 4])), "clicks and the title pass through");
        assert!((462..590).all(|x| (0..h).all(|y| pixel(&p, w, x, y) == [32, 32, 32, 255])));
        assert_eq!((pixel(&p, w, 0, 0)[3], pixel(&p, w, w - 1, 0)[3]), (0, 0), "both corners of the window");
        assert_eq!(light_at(d.x[2] as i32, d.y as i32, w, h, 1.0, true), Some(2));
        assert_eq!(light_at(w - 20, 15, w, h, 1.0, true), None);
    }

    #[test]
    fn behind_other_windows_the_lights_are_grey_until_the_pointer_comes() {
        let light = |look: &Look| {
            let d = discs(138, 32, 1.0, false);
            pixel(&paint(138, 32, look, 1.0), 138, d.x[2] as i32 + 5, d.y as i32)
        };
        let back = Look { front: false, ..LOOK };
        let [r, g, b, _] = light(&back);
        assert!(r == g && g == b);
        assert_eq!(light(&Look { signs: true, ..back }), light(&Look { signs: true, ..LOOK }));
    }

    #[test]
    fn a_window_that_dies_is_only_an_answer() {
        let gone = sys::hwnd(0x7fff_fff1);
        assert!(measure(gone).is_err() && measured(0x7fff_fff1).is_none());
        let mut asker = Asker { h: gone, until: Instant::now() + Duration::from_millis(50), refused: false };
        assert_eq!(asker.ask(1, 1), None);
    }

    /// What this Windows really says about a window of the test that is never shown.
    #[test]
    fn a_real_title_bar_is_covered_whole() {
        let _px = sys::PhysicalPixels::enter();
        let style = WS_OVERLAPPEDWINDOW;
        let h = unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), style, 50, 50, 900, 400, None, None, None, None) }
            .expect("a hidden window");
        let m = measured(sys::raw(h)).expect("measured");
        println!("{m:?}, {:?}", measure(h));
        assert!(m.normal);
        for r in [m.told, m.answered].into_iter().flatten().filter(|r| r.w > 0) {
            assert!(r.x >= m.covered.x && r.x + r.w <= m.covered.x + m.covered.w + 2, "{m:?}");
        }
        let _ = unsafe { DestroyWindow(h) };
    }

    #[test]
    fn a_program_that_never_answers_does_not_hold_us() {
        // The window belongs to this thread, which waits and takes no messages.
        let (tx, rx) = std::sync::mpsc::channel();
        let (done, end) = std::sync::mpsc::channel::<()>();
        let owner = std::thread::spawn(move || {
            let style = WS_OVERLAPPEDWINDOW;
            let h = unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), style, 50, 50, 600, 400, None, None, None, None) };
            let _ = tx.send(h.as_ref().map(|h| sys::raw(*h)).unwrap_or(0));
            let _ = end.recv();
            if let Ok(h) = h {
                let _ = unsafe { DestroyWindow(h) };
            }
        });
        let h = sys::hwnd(rx.recv().expect("the other thread runs"));
        let begin = Instant::now();
        let mut asker = Asker { h, until: begin + Duration::from_millis(100), refused: false };
        let found = find(FRAME, 1.0, &mut |x, y| asker.ask(x, y));
        assert_eq!(found, Found::NoAnswer);
        assert!(begin.elapsed() < Duration::from_millis(400), "{:?}", begin.elapsed());
        // A normal title bar is drawn by Windows: it is measured without a question.
        let _px = sys::PhysicalPixels::enter();
        let place = measure(h).expect("measured");
        assert!(place.is_left(), "{place:?}");
        let _ = done.send(());
        assert!(owner.join().is_ok());
    }

    #[test]
    fn beside_the_lights_is_title_bar_and_its_edge_resizes() {
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let edge = (4.0 * scale) as i32;
            assert_eq!((bar_hit(0, true, scale), bar_hit(edge - 1, true, scale)), (HTTOP, HTTOP));
            assert_eq!((bar_hit(edge, true, scale), bar_hit(0, false, scale)), (HTCAPTION, HTCAPTION));
        }
        let first = Some((1000, 50, 60));
        assert!(is_double(first, (1400, 52, 58), 500, (4, 4)));
        assert!(!is_double(first, (1501, 50, 60), 500, (4, 4)) && !is_double(first, (1400, 55, 60), 500, (4, 4)));
        assert!(is_double(Some((u32::MAX - 100, 0, 0)), (200, 0, 0), 500, (4, 4)), "the clock started again");
        assert!(!is_double(None, (1, 0, 0), 500, (4, 4)));
    }

    fn hidden_window(style: WINDOW_STYLE) -> HWND {
        unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), style, 50, 50, 900, 400, None, None, None, None) }
            .expect("a hidden window")
    }

    /// An overlay without a window of its own, on a window of the test. In front, so that nothing is brought there.
    fn pretend(h: HWND, right: bool) -> Overlay {
        let mut o = Overlay::new(HWND::default(), h, sys::window_ids(h));
        o.place = measure(h).ok().map(|p| if right { Place { side: Side::Right, ..p } } else { p });
        (o.size, o.front) = ((900, 400), true);
        o
    }

    /// What was posted to the window, without what Windows sends by itself.
    fn posted(h: HWND) -> Vec<(u32, u32)> {
        let (mut got, mut m) = (Vec::new(), MSG::default());
        while unsafe { PeekMessageW(&mut m, Some(h), 0, 0, PM_REMOVE) }.as_bool() {
            if m.message == WM_PAINT {
                unsafe { DispatchMessageW(&m) }; // it comes again and again until somebody paints
            }
            got.push((m.message, m.wParam.0 as u32));
        }
        let mouse = [WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCLBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_NCRBUTTONDOWN, WM_NCRBUTTONUP, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSCOMMAND];
        got.retain(|g| mouse.contains(&g.0));
        got
    }

    fn at(x: i32, y: i32) -> LPARAM {
        LPARAM(((y << 16) | x) as isize)
    }

    #[test]
    fn beside_the_lights_no_press_ever_reaches_the_program() {
        let _px = sys::PhysicalPixels::enter();
        let h = hidden_window(WS_OVERLAPPEDWINDOW);
        for right in [true, false] {
            let mut o = pretend(h, right);
            let p = o.place.expect("measured");
            let wide = o.width(&p);
            // The outer pixels, above and below the lights: all over the buttons of the program.
            for (x, y) in [(wide - 1, p.h / 2), (wide - 8, p.h / 2), (wide - 30, 0), (wide - 30, p.h - 1), (wide - 2, p.h - 1)] {
                assert!(o.under(x, y).is_none(), "{x} {y}");
                o.bar_press = None;
                o.mouse(WM_LBUTTONDOWN, WPARAM(1), at(x, y));
                o.mouse(WM_MOUSEMOVE, WPARAM(1), at(x + 1, y));
                o.mouse(WM_LBUTTONUP, WPARAM(0), at(x + 1, y));
                assert!(o.armed.is_none() && o.drag.is_none());
            }
            assert_eq!(posted(h), [], "a plain click, right {right}");
            // Two clicks in one place.
            for _ in 0..2 {
                o.mouse(WM_LBUTTONDOWN, WPARAM(1), at(wide - 5, 20));
                o.mouse(WM_LBUTTONUP, WPARAM(0), at(wide - 5, 20));
            }
            o.mouse(WM_RBUTTONDOWN, WPARAM(2), at(wide - 5, 20));
            o.mouse(WM_RBUTTONUP, WPARAM(0), at(wide - 5, 20));
            let menu = [(WM_NCLBUTTONDBLCLK, HTCAPTION)];
            let own = [(WM_SYSCOMMAND, SC_MAXIMIZE)];
            assert_eq!(posted(h), if right { &own[..] } else { &menu[..] });
        }
        let _ = unsafe { DestroyWindow(h) };
    }

    #[test]
    fn a_pull_moves_the_window_once_and_at_the_edge_resizes_it() {
        let _px = sys::PhysicalPixels::enter();
        let h = hidden_window(WS_OVERLAPPEDWINDOW);
        for right in [true, false] {
            let mut o = pretend(h, right);
            let pull = |o: &mut Overlay, y: i32| {
                o.bar_press = None;
                o.mouse(WM_LBUTTONDOWN, WPARAM(1), at(10, y));
                o.mouse(WM_MOUSEMOVE, WPARAM(1), at(60, y));
                o.mouse(WM_MOUSEMOVE, WPARAM(1), at(80, y));
            };
            let below = o.place.expect("measured").h - 1;
            pull(&mut o, below);
            assert_eq!(posted(h), [(WM_SYSCOMMAND, SC_MOVE | HTCAPTION)]);
            pull(&mut o, below);
            assert_eq!(posted(h), [], "the program has not taken the first one yet");
            // Given up, and only then the window begins: it is looked after again, but only once.
            o.let_go();
            o.on_event(EVENT_SYSTEM_MOVESIZESTART);
            assert!(o.drag.is_some());
            o.on_event(EVENT_SYSTEM_MOVESIZEEND);
            assert!(o.drag.is_none());
            o.on_event(EVENT_SYSTEM_MOVESIZESTART);
            assert!(o.drag.is_none(), "a move that did not come from us");
            pull(&mut o, 0);
            assert_eq!(posted(h), [(WM_SYSCOMMAND, SC_SIZE | WMSZ_TOP)]);
            o.let_go();
            // Let go outside, seen at the next move over us: nothing is pulled any more.
            o.bar_press = None;
            o.mouse(WM_LBUTTONDOWN, WPARAM(1), at(10, below));
            o.mouse(WM_MOUSEMOVE, WPARAM(0), at(11, below));
            assert!(o.armed.is_none());
            o.mouse(WM_MOUSEMOVE, WPARAM(1), at(80, below));
            assert_eq!(posted(h), []);
        }
        let _ = unsafe { DestroyWindow(h) };
    }

    /// An overlay on a program with its own bar, which may have a strip.
    fn on_stand_in(h: HWND) -> Overlay {
        let instance = unsafe { GetModuleHandleW(None) }.expect("this program");
        register(instance.into());
        let mut o = Overlay::new(new_window(instance.into()).expect("a window"), h, sys::window_ids(h));
        (o.strips, o.trial, o.front) = (true, true, true);
        o
    }

    /// Looks as the timers would, until it is settled. How often the window was told to go somewhere else, and the place.
    fn settle(o: &mut Overlay) -> (u32, Place) {
        for told in 0..8 {
            // On a busy PC the answer may come too late. Then it is asked again, as in life.
            let mut place = measure(o.target);
            for _ in 0..20 {
                if place.is_ok() { break; }
                caps::tests::pump(50);
                place = measure(o.target);
            }
            if let Some(p) = o.crown(o.target, place.expect("measured")) {
                let r = rect_of(o.target).expect("a place");
                (o.place, o.size) = (Some(p), (r.w, r.h));
                return (told, p);
            }
            caps::tests::pump(310);
        }
        panic!("it never settles");
    }

    fn is_maximised(h: HWND) -> bool {
        unsafe { IsZoomed(h) }.as_bool()
    }

    #[test]
    fn a_program_with_its_own_bar_gets_a_strip_and_a_patch_and_all_is_taken_back() {
        caps::tests::unseen_desk(None);
        let _px = sys::PhysicalPixels::enter();
        for (zoom, y) in [(false, 300), (false, 0), (true, 300)] {
            let h = caps::tests::stand_in(Rect { x: 200, y, w: 1200, h: 500 }, zoom, caps::tests::FIRM);
            let (before, was) = (rect_of(h).expect("a place"), caps::tests::normal_of(h));
            let mut o = on_stand_in(h);
            // Off: the lights stand over its buttons, and nothing is changed.
            o.strips = false;
            let old = measure(h).expect("measured");
            assert_eq!((old.side, o.crown(h, old)), (Side::Right, Some(old)));
            assert!(o.patch.is_none() && !o.crowned && caps::mark_of(h).is_none() && rect_of(h) == Some(before));

            o.strips = true;
            let (told, p) = settle(&mut o);
            let (r, high) = (rect_of(h).expect("a place"), caps::height(p.scale));
            let work = sized(sys::monitor_rects(sys::monitor_of(h)).expect("a screen").1);
            assert!(p.is_cap() && caps::mark_of(h).is_some() && !is_maximised(h), "{p:?}");
            assert_eq!((caps::zoomed(sys::raw(h)), o.large.is_some()), (zoom, zoom));
            let at = p.on(r);
            if zoom {
                assert!(told <= 2 && (at.x, at.w) == (work.x, work.w) && (at.y - work.y).abs() <= 2, "{told} {at:?}");
            } else {
                assert_eq!((told, r.y), if y == 300 { (0, 300) } else { (1, work.y + high) });
            }
            // The patch covers the buttons, up to the edge of what is seen.
            let cover = o.patch.as_ref().and_then(|p| p.buttons).expect("a patch");
            assert!(cover.side == Side::Right && cover.w >= 3 * 46 && cover.on(r).y == at.y + high && cover.edge == 0, "{cover:?}");
            assert_eq!(cover.on(r).x + cover.w, at.x + at.w);
            assert!(lower_below(h, o.hwnd) && is_right_below(h, o.hwnd) && !is_right_above(h, o.hwnd));

            drop(o);
            assert_eq!((rect_of(h), is_maximised(h), caps::tests::normal_of(h)), (Some(before), zoom, was), "taken back");
            assert!(caps::mark_of(h).is_none() && !caps::zoomed(sys::raw(h)));
            let _ = unsafe { DestroyWindow(h) };
        }
    }

    #[test]
    fn a_window_that_was_moved_a_little_by_hand_stays_there_when_all_is_put_back() {
        caps::tests::unseen_desk(None);
        let _px = sys::PhysicalPixels::enter();
        let top = caps::tests::free_top();
        // Moved, made wider, and moved further before it is minimised. The last one is not touched and goes back.
        for (x, y, wider, down) in [(30, 20, 0, false), (0, 0, 30, false), (5, 150, 0, true), (0, 0, 0, false)] {
            let first = Rect { x: 200, y: top, w: 1200, h: 500 };
            let h = caps::tests::stand_in(first, false, caps::tests::FIRM);
            let mut o = on_stand_in(h);
            let (told, place) = settle(&mut o);
            assert!(told > 0 && place.is_cap() && rect_of(h).is_some_and(|r| r.y > top), "moved down for its strip");
            let r = rect_of(h).expect("a place");
            let by_hand = Rect { x: r.x + x, y: r.y + y, w: r.w + wider, h: r.h };
            let _ = unsafe { SetWindowPos(h, None, by_hand.x, by_hand.y, by_hand.w, by_hand.h, SWP_NOZORDER | SWP_NOACTIVATE) };
            o.on_event(EVENT_SYSTEM_MOVESIZEEND);
            settle(&mut o);
            let held = (rect_of(h), caps::mark_of(h), caps::zoomed(sys::raw(h)));
            if down {
                let _ = unsafe { ShowWindow(h, SW_SHOWMINNOACTIVE) };
            }
            caps::undo_all(vec![h]);
            if down {
                let _ = unsafe { ShowWindow(h, SW_SHOWNOACTIVATE) };
            }
            let should = if (x, y, wider) == (0, 0, 0) { first } else { by_hand };
            assert_eq!(rect_of(h), Some(should), "{x} {y} {wider}: {first:?} went to {r:?}, by hand to {by_hand:?}, and was {held:?} before the end");
            drop(o);
            let _ = unsafe { DestroyWindow(h) };
        }
    }

    #[test]
    fn green_and_the_programs_own_command_make_it_large_and_small_again() {
        caps::tests::unseen_desk(None);
        let _px = sys::PhysicalPixels::enter();
        let h = caps::tests::stand_in(Rect { x: 200, y: 300, w: 1200, h: 500 }, false, caps::tests::FIRM);
        let (before, large) = (rect_of(h), || caps::zoomed(sys::raw(h)));
        let mut o = on_stand_in(h);
        settle(&mut o);
        o.click(2);
        assert!(large() && !is_maximised(h), "at once");
        assert!(settle(&mut o).0 == 0 && o.large.is_some());
        o.click(2);
        assert!(!large() && rect_of(h) == before);
        settle(&mut o);
        // Its own command: large at the first time, at home at the second.
        let own = || unsafe { SendMessageW(h, WM_SYSCOMMAND, Some(WPARAM(SC_MAXIMIZE as usize)), None) };
        own();
        assert!(is_maximised(h));
        assert!(settle(&mut o).1.is_cap() && large() && !is_maximised(h));
        own();
        settle(&mut o);
        assert!(!large() && rect_of(h) == before, "{:?}", rect_of(h));
        // By hand somewhere else: an ordinary window, which stays there when all is taken back.
        std::thread::sleep(Duration::from_millis(3000));
        o.click(2);
        settle(&mut o);
        let _ = unsafe { SetWindowPos(h, None, 260, 330, 1000, 420, SWP_NOZORDER | SWP_NOACTIVATE) };
        o.on_event(EVENT_SYSTEM_MOVESIZEEND);
        assert!(!large() && o.large.is_none());
        settle(&mut o);
        drop(o);
        assert_eq!((rect_of(h), is_maximised(h)), (Some(Rect { x: 260, y: 330, w: 1000, h: 420 }), false));
        let _ = unsafe { DestroyWindow(h) };
    }

    #[test]
    fn a_program_that_does_not_take_the_size_stays_maximised_with_its_lights_at_the_right() {
        // Each on a thread of its own: one that has a window of ours can never go to another desktop.
        for kind in [caps::tests::SMALL, caps::tests::STUBBORN] { std::thread::spawn(move || {
            caps::tests::unseen_desk(None);
            let _px = sys::PhysicalPixels::enter();
            let h = caps::tests::stand_in(Rect { x: 200, y: 300, w: 700, h: 500 }, true, kind);
            let (before, was) = (rect_of(h), caps::tests::normal_of(h));
            let mut o = on_stand_in(h);
            let (told, p) = settle(&mut o);
            caps::tests::pump(100);
            assert!(p.side == Side::Right && told <= 5, "{kind}: {told} {p:?}");
            assert_eq!((rect_of(h), is_maximised(h), caps::tests::normal_of(h)), (before, true, was), "{kind}");
            assert!(!caps::zoomed(sys::raw(h)) && caps::mark_of(h).is_none() && o.patch.is_none());
            assert_eq!(settle(&mut o), (0, p), "for good");
            drop(o);
            let _ = unsafe { DestroyWindow(h) };
        }).join().unwrap_or_else(|_| panic!("kind {kind}")); }
    }

    /// All of it with its timers and events: the windows are real, on a desktop that nobody sees.
    #[test]
    fn a_whole_life_of_a_strip() {
        caps::tests::unseen_desk(None);
        let h = {
            let _px = sys::PhysicalPixels::enter();
            caps::tests::stand_in(Rect { x: 200, y: 300, w: 1200, h: 500 }, false, caps::tests::FIRM)
        };
        let raw = sys::raw(h);
        CREW.set(Some(Crew::new(Some(h)).expect("a crew").with_strips()));
        let guard = Guard;
        let wait = |what: &str, ok: &dyn Fn(&caps::Measured) -> bool| {
            let begin = Instant::now();
            loop {
                let m = caps::measured(raw).expect("measured");
                if ok(&m) {
                    return m;
                }
                assert!(begin.elapsed() < Duration::from_secs(4), "{what}: {m:?}");
                caps::tests::pump(30);
            }
        };
        let on_top = |m: &caps::Measured| m.behind && m.strip.is_some_and(|s| (s.x, s.w) == (m.seen.x, m.seen.w) && s.y < m.seen.y && s.y + s.h > m.seen.y);
        let first = wait("a strip", &on_top);
        let _px = sys::PhysicalPixels::enter();
        // It goes along, and away with a minimised window.
        let _ = unsafe { SetWindowPos(h, None, 260, 380, 1000, 400, SWP_NOZORDER | SWP_NOACTIVATE) };
        wait("moved", &|m| m.window.x == 260 && on_top(m));
        let _ = unsafe { ShowWindow(h, SW_SHOWMINNOACTIVE) };
        wait("minimised", &|m| m.strip.is_none());
        let _ = unsafe { ShowWindow(h, SW_SHOWNOACTIVATE) };
        wait("back", &on_top);
        let _ = unsafe { ShowWindow(h, SW_SHOWMAXIMIZED) };
        let large = wait("large", &|m| m.zoomed && !m.maximised && on_top(m));
        assert!(large.strip.is_some_and(|s| (s.y - large.work.y).abs() <= 2 && s.w == large.work.w), "{large:?}");
        let _ = unsafe { ShowWindow(h, SW_SHOWMAXIMIZED) };
        wait("home", &|m| !m.zoomed && !m.maximised && m.window == Rect { x: 260, y: 380, w: 1000, h: 400 } && on_top(m));
        // To the upper edge.
        let _ = unsafe { SetWindowPos(h, None, 260, large.work.y, 1000, 400, SWP_NOZORDER | SWP_NOACTIVATE) };
        wait("room", &|m| m.moved > 0 && on_top(m) && m.strip.is_some_and(|s| s.y == m.work.y));
        drop(guard);
        let end = caps::measured(raw).expect("measured");
        assert!(!end.marked && end.strip.is_none() && end.window.y == large.work.y && first.marked, "{end:?}");
        let _ = unsafe { DestroyWindow(h) };
    }

    #[test]
    fn the_strip_is_a_title_bar_for_the_mouse() {
        caps::tests::unseen_desk(None);
        let _px = sys::PhysicalPixels::enter();
        let h = caps::tests::stand_in(Rect { x: 200, y: 300, w: 1200, h: 500 }, false, caps::tests::PLAIN);
        let mut o = on_stand_in(h);
        let (_, p) = settle(&mut o);
        let middle = caps::height(p.scale) / 2;
        posted(h);
        let click = |o: &mut Overlay| {
            o.mouse(WM_LBUTTONDOWN, WPARAM(1), at(600, middle));
            o.mouse(WM_LBUTTONUP, WPARAM(0), at(600, middle));
        };
        click(&mut o);
        assert!(posted(h).is_empty() && !caps::zoomed(sys::raw(h)), "a plain click");
        click(&mut o);
        assert!(caps::zoomed(sys::raw(h)) && o.large.is_some(), "a double click");
        o.click(2);
        o.bar_press = None;
        posted(h);
        o.mouse(WM_LBUTTONDOWN, WPARAM(1), at(600, middle));
        o.mouse(WM_MOUSEMOVE, WPARAM(1), at(700, middle));
        assert_eq!(posted(h), [(WM_SYSCOMMAND, SC_MOVE | HTCAPTION)]);
        assert!(o.drag.is_some());
        o.let_go();
        // The window menu, at the pointer.
        o.mouse(WM_RBUTTONDOWN, WPARAM(2), at(600, middle));
        o.mouse(WM_RBUTTONUP, WPARAM(0), at(600, middle));
        let mut m = MSG::default();
        assert!(unsafe { PeekMessageW(&mut m, Some(h), 0x0313, 0x0313, PM_REMOVE) }.as_bool());
        // The lights, and nothing of them on the part behind the program.
        let d = p.side.discs(o.width(&p), p.h, p.scale);
        assert_eq!([0, 1, 2].map(|i| o.under(d.x[i] as i32, d.y as i32).map(|u| u.1)), [Some(0), Some(1), Some(2)]);
        assert!(o.under(d.x[0] as i32, p.h - 1).is_none());
        o.click(0);
        assert_eq!(posted(h), [(WM_SYSCOMMAND, SC_CLOSE)]);
        // The buttons of the program are covered: nothing gets through.
        let (wide, bar) = (o.width(&p), caps::height(p.scale));
        for msg in [WM_LBUTTONDOWN, WM_LBUTTONUP, WM_RBUTTONDOWN, WM_RBUTTONUP] {
            o.on_patch(msg, WPARAM(1), at(wide - 20, 10));
        }
        assert!(posted(h).is_empty() && o.armed.is_none());
        // But the side buttons of the mouse do, on the strip as on the patch: back, then forward.
        o.mouse(WM_XBUTTONUP, WPARAM(1 << 16), at(600, 10));
        o.on_patch(WM_XBUTTONUP, WPARAM(2 << 16), at(wide - 20, 10));
        for word in [1, 2] {
            assert!(unsafe { PeekMessageW(&mut m, Some(h), WM_APPCOMMAND, WM_APPCOMMAND, PM_REMOVE) }.as_bool());
            assert_eq!((m.wParam.0, m.lParam.0 >> 16), (h.0 as usize, 0x8000 | word));
        }
        // The covered line at the upper edge is part of the strip: it can be pulled there too.
        o.bar_press = None;
        o.on_patch(WM_LBUTTONDOWN, WPARAM(1), at(600, 1));
        o.mouse(WM_MOUSEMOVE, WPARAM(1), at(700, bar + 1));
        assert_eq!(posted(h), [(WM_SYSCOMMAND, SC_MOVE | HTCAPTION)]);
        o.let_go();
        drop(o);
        let _ = unsafe { DestroyWindow(h) };
    }

    #[test]
    fn buttons_that_do_not_answer_are_covered_when_they_were_seen_twice() {
        use caps::tests::{corner, DARK, SILENT};
        caps::tests::unseen_desk(None);
        let _px = sys::PhysicalPixels::enter();
        let h = caps::tests::stand_in(Rect { x: 200, y: 300, w: 1200, h: 500 }, false, SILENT);
        assert_eq!(measure(h), Err(true));
        let mut o = on_stand_in(h);
        let p = o.crown(h, bare(h).expect("the main window")).expect("a strip");
        (o.place, o.size, o.ground, o.bare) = (Some(p), (1200, 500), Some((DARK.0, true)), true);
        let paper = corner(p.scale, DARK, 40.0, 16.0, false);
        let picture = || Some(shot::Pixels { w: paper.w as u32, h: paper.h as u32, rgba: paper.rgba() });
        let covered = |o: &Overlay| o.patch.as_ref().expect("a patch").places(rect_of(h).expect("a place"), &p).1;
        o.seek(&p, || None);
        o.seek(&p, picture);
        assert_eq!(covered(&o), None, "seen once");
        o.seek(&p, picture);
        let (b, px) = (covered(&o).expect("seen twice"), |n: f32| (n * p.scale).round() as i32);
        assert!(b.x + b.w == p.on(rect_of(h).expect("a place")).w && (b.w - px(120.0)).abs() <= 3 && b.y == 0 && (b.h - px(32.0)).abs() <= 3, "{b:?}");
        assert_eq!(o.patch.as_ref().and_then(|p| p.ground), Some(DARK.0));
        o.seek(&p, || panic!("they are covered now"));
        // Another size: uncovered, and looked for again. Behind other windows nobody looks.
        o.size = (1200, 600);
        o.seek(&p, || panic!("the patch is still there"));
        assert_eq!(covered(&o), None);
        o.front = false;
        o.seek(&p, || panic!("not in front"));
        drop(o);
        let _ = unsafe { DestroyWindow(h) };
    }

    #[test]
    fn home_ends_it_at_once_for_somebody_who_places_the_window() {
        caps::tests::unseen_desk(None);
        let _px = sys::PhysicalPixels::enter();
        let (small, half) = (Rect { x: 200, y: 300, w: 1200, h: 500 }, Rect { x: 40, y: 100, w: 1000, h: 900 });
        let h = caps::tests::stand_in(small, true, caps::tests::FIRM);
        let (raw, normal) = (sys::raw(h), caps::tests::normal_of(h));
        let mut o = on_stand_in(h);
        assert!(!caps::home(raw), "not large by us yet");
        settle(&mut o);
        assert!(caps::zoomed(raw) && caps::home(raw));
        assert!(!caps::zoomed(raw) && !is_maximised(h) && caps::tests::normal_of(h) == normal && rect_of(h) == Some(small));
        // Into a half, and the strip takes it for what it is.
        let _ = unsafe { SetWindowPos(h, None, half.x, half.y, half.w, half.h, SWP_NOZORDER | SWP_NOACTIVATE) };
        assert!(settle(&mut o).1.is_cap() && o.large.is_none() && rect_of(h) == Some(half));
        // The way back of the menu: the earlier size, then maximised. Green knows that size.
        let _ = unsafe { SetWindowPos(h, None, small.x, small.y, small.w, small.h, SWP_NOZORDER | SWP_NOACTIVATE) };
        let _ = unsafe { ShowWindow(h, SW_SHOWMAXIMIZED) };
        settle(&mut o);
        assert!(caps::zoomed(raw));
        o.click(2);
        assert!(!caps::zoomed(raw) && rect_of(h) == Some(small));
        drop(o);
        assert!(!caps::home(raw) && !caps::home(0x7fff_fff1));
        let _ = unsafe { DestroyWindow(h) };
    }

    #[test]
    fn in_explorer_the_drawn_buttons_count() {
        // As measured in the Control Panel at 150 %.
        let (answered, told) = (Rect { x: 2392, y: 42, w: 157, h: 43 }, Rect { x: 2330, y: 42, w: 220, h: 44 });
        assert_eq!(as_drawn(answered, Some(told), 1.5), Rect { x: 2330, w: 219, ..answered });
        assert_eq!(as_drawn(answered, None, 1.5), answered);
        // Nonsense, somewhere else, or narrower than what answers.
        for t in [Rect { w: 0, ..told }, Rect { x: 1000, ..told }, Rect { x: 2450, w: 100, ..told }] {
            assert_eq!(as_drawn(answered, Some(t), 1.5), answered);
        }
    }

    #[test]
    fn a_strip_is_whole_and_round_only_above() {
        for scale in [1.0f32, 1.5, 2.0] {
            let px = |n: f32| (n * scale).round() as i32;
            let (w, h, bar) = (px(600.0), px(40.0), px(28.0));
            let look = Look { side: Side::Cap { bar }, ..LOOK };
            let (p, d) = (paint(w, h, &look, scale), look.side.discs(w, h, scale));
            assert_eq!((d.x[0] - d.r).round() as i32, px(9.0), "from the left");
            assert!((d.y - bar as f32 / 2.0).abs() <= 1.0);
            for (x, drop) in d.x.into_iter().zip(DROPS[1]) {
                assert!(is_drop(pixel(&p, w, x as i32, d.y as i32), drop));
            }
            assert_eq!((pixel(&p, w, 0, 0)[3], pixel(&p, w, w - 1, 0)[3]), (0, 0));
            assert!((px(100.0)..w).step_by(7).all(|x| pixel(&p, w, x, bar) == [32, 32, 32, 255]));
            assert_eq!((pixel(&p, w, 0, h - 1), pixel(&p, w, w - 1, h - 1)), ([32, 32, 32, 255], [32, 32, 32, 255]));
        }
        // The edge of the program is no longer kept free under a strip.
        let place = Place { kind: Kind { dpi: 96, zoomed: false, style: 0 }, side: Side::Right, left: 0, right: 9, top: 1, w: 137, h: 39, scale: 1.0, edge: 1 };
        assert_eq!(to_the_edge(place, 8, 0), Place { right: 8, top: 0, w: 138, h: 40, edge: 0, ..place });
        assert_eq!(to_the_edge(Place { right: 20, top: 6, ..place }, 8, 0), Place { right: 20, top: 6, edge: 0, ..place });
    }

    #[test]
    fn a_window_that_waits_for_its_dialog_gets_nothing() {
        let _px = sys::PhysicalPixels::enter();
        let h = hidden_window(WS_OVERLAPPEDWINDOW | WS_DISABLED);
        for right in [true, false] {
            let mut o = pretend(h, right);
            for x in [5, 30, 800] {
                for (msg, keys) in [(WM_LBUTTONDOWN, 1), (WM_MOUSEMOVE, 1), (WM_LBUTTONUP, 0), (WM_RBUTTONDOWN, 2), (WM_RBUTTONUP, 0)] {
                    o.mouse(msg, WPARAM(keys), at(if msg == WM_MOUSEMOVE { x + 40 } else { x }, 20));
                }
            }
            assert!(o.armed.is_none() && o.drag.is_none() && o.pressed.is_none());
        }
        assert_eq!(posted(h), []);
        let _ = unsafe { DestroyWindow(h) };
    }

    /// A program that begins to move `late` after it was told, and stops when it gets the release. When the person lets
    /// go while it moves and `takes` is set, it sees that itself. All in milliseconds. Returns the releases we sent, when
    /// the window stopped, and when we stopped looking.
    fn play(late: u64, up: u64, takes: bool, hung_until: u64) -> (Vec<u64>, Option<u64>, u64) {
        let (start, ms) = (Instant::now(), Duration::from_millis);
        let (mut drag, mut sent, mut stopped) = (Drag::default(), Vec::new(), None);
        for t in (80..60_000).step_by(80) {
            if takes && stopped.is_none() && up > late && t >= up {
                stopped = Some(up);
            }
            let moving = t >= late && stopped.is_none();
            match drag.step(t >= up, moving, t < hung_until, start + ms(t)) {
                Step::Wait => {}
                Step::Release => {
                    sent.push(t);
                    stopped = stopped.or(moving.then_some(t));
                }
                Step::Done => return (sent, stopped, t),
            }
        }
        panic!("never done");
    }

    #[test]
    fn a_window_never_sticks_to_the_pointer() {
        // As usual: it begins at once and sees the release itself. It gets none from us.
        assert_eq!(play(10, 2000, true, 0), (vec![], Some(2000), 2000));
        // It begins late, the button is still down: the same.
        assert!(play(1500, 3000, true, 0).0.is_empty());
        // Press, late start, release outside: one release soon after it begins, then it is over.
        for late in [500, 2000, 5000] {
            let (sent, stopped, done) = play(late, 200, false, 0);
            assert_eq!(sent.len(), 1, "late {late}");
            assert!(stopped.is_some_and(|t| t >= late && t <= late + 240) && done <= late + 400, "late {late}: {stopped:?} {done}");
        }
        // It hangs for half a minute and only then begins.
        let (sent, stopped, _) = play(30_000, 200, false, 29_900);
        assert!(sent.len() == 1 && stopped.is_some_and(|t| t <= 30_240));
        // The release was lost while it moved.
        assert_eq!(play(10, 1000, false, 0).0.len(), 1);
        // It never begins: we stop looking after a while and send nothing.
        let (sent, stopped, done) = play(u64::MAX, 200, false, 0);
        assert!(sent.is_empty() && stopped.is_none() && (6000..6500).contains(&done), "{done}");
        // It does not take our release either: not more than one a second.
        let (mut drag, start) = (Drag::default(), Instant::now());
        let sent = (1..=125).filter(|n| drag.step(true, true, false, start + Duration::from_millis(n * 80)) == Step::Release).count();
        assert!((9..=10).contains(&sent), "{sent} in ten seconds");
    }

    #[test]
    fn a_small_move_is_no_pull() {
        assert!(!is_drag((10, 10), (14, 6), (4, 4)) && is_drag((10, 10), (15, 10), (4, 4)) && is_drag((10, 10), (10, 5), (4, 4)));
    }

    #[test]
    fn windows_with_more_rights_are_passed_when_nobody_sees_them() {
        // Capital letters refuse, "h" and "H" are hidden, "^" is the end.
        let place = |above: &str| first_that_goes(above.chars(), Some('^'), |c| !c.is_uppercase(), |c| c.eq_ignore_ascii_case(&'h'));
        assert_eq!((place("a"), place("ha"), place("")), (Some('a'), Some('h'), Some('^')));
        assert_eq!((place("Ha"), place("HHb"), place("HH")), (Some('a'), Some('b'), Some('^')), "a hidden agent with more rights is no wall");
        assert_eq!((place("Aa"), place("HAa")), (None, None), "never over a window that can be seen");
    }

    #[test]
    fn a_foreign_window_in_between_is_seen() {
        use Above::*;
        let ok = |list: &[Above]| nothing_between(list.iter().copied());
        assert!(ok(&[Ours]) && ok(&[Unseen, Unseen, Ours, Foreign]) && ok(&[ItsOwn, Unseen, Ours]));
        assert!(!ok(&[Foreign, Ours]) && !ok(&[Unseen, Foreign, Ours]) && !ok(&[ItsOwn, Foreign, Ours]));
        assert!(!ok(&[]) && !ok(&[Unseen, ItsOwn]), "ours is not above it at all");
    }

    #[test]
    fn a_new_theme_takes_the_old_colour_from_covered_title_bars() {
        let (seen, old, new) = (Some(([1; 3], true)), Some(([2; 3], true)), Some(([3; 3], true)));
        assert_eq!(ground_for(seen, old, new, true, true), seen, "what is on the screen is right");
        assert_eq!(ground_for(None, old, new, false, false), old, "covered: as it was");
        assert_eq!(ground_for(None, old, new, true, false), new, "covered, and a new theme");
        assert_eq!(ground_for(None, old, new, false, true), new, "covered, and coloured by `frames`");
        assert_eq!(ground_for(None, old, None, true, false), old, "its own bar: the best we have");

        let h = hidden_window(WS_OVERLAPPEDWINDOW);
        let mut c = Crew::new(Some(h)).expect("a crew");
        assert!(c.overlays.len() == 1 && !c.overlays[0].stale);
        c.overlays[0].patience.tries = 5;
        c.on(c.hub, THEME, WPARAM(0), LPARAM(0));
        assert!(c.overlays[0].stale && c.overlays[0].patience.tries == 0, "it looks again");
        drop(c);
        let _ = unsafe { DestroyWindow(h) };
    }

    #[test]
    fn frames_going_on_and_off_is_told_and_heard() {
        let h = hidden_window(WS_OVERLAPPEDWINDOW);
        let mut c = Crew::new(Some(h)).expect("a crew");
        // Told by the other thread for this very window.
        let told = |hub: HWND| {
            let (mut m, mut n) = (MSG::default(), 0);
            while unsafe { PeekMessageW(&mut m, Some(hub), DRESS, DRESS, PM_REMOVE) }.as_bool() {
                n += (m.wParam.0 as i64 == sys::raw(h)) as u32;
            }
            n
        };
        let frames = frames::start_on(&[sys::raw(h)]).expect("starts");
        assert_eq!(told(c.hub), 1);
        assert!(frames::bar_of(sys::raw(h)).is_some());
        c.overlays[0].dark = Some(true);
        c.on(c.hub, DRESS, WPARAM(sys::raw(h) as usize), LPARAM(0));
        assert_eq!(c.overlays[0].dark, Some(true), "still coloured: the title stays ours");
        drop(frames);
        assert_eq!(told(c.hub), 1);
        c.on(c.hub, DRESS, WPARAM(sys::raw(h) as usize), LPARAM(0));
        assert_eq!(c.overlays[0].dark, None, "the text of Windows is back, ours goes at once");
        drop(c);
        let _ = unsafe { DestroyWindow(h) };
    }

    #[test]
    fn the_order_is_looked_at_only_so_often() {
        let h = hidden_window(WS_OVERLAPPEDWINDOW);
        let mut c = Crew::new(Some(h)).expect("a crew");
        let mut times = Vec::new();
        let begin = Instant::now();
        while begin.elapsed() < Duration::from_millis(450) {
            // Events all the time, and the timer whenever Windows brings it.
            c.on_event(EVENT_OBJECT_REORDER, HWND::default());
            let mut m = MSG::default();
            while unsafe { PeekMessageW(&mut m, Some(c.hub), WM_TIMER, WM_TIMER, PM_REMOVE) }.as_bool() {
                c.on(c.hub, WM_TIMER, m.wParam, LPARAM(0));
            }
            if times.last() != Some(&c.orders.0) {
                times.push(c.orders.0);
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        let times: Vec<_> = times.into_iter().flatten().collect();
        assert!((3..=5).contains(&times.len()), "{}", times.len());
        assert!(times.windows(2).all(|t| t[1] - t[0] >= ORDERS));
        drop(c);
        let _ = unsafe { DestroyWindow(h) };
    }

    #[test]
    fn letters_that_inter_does_not_have_still_show() {
        let ink = |l: &Line| l.cover.iter().map(|&c| c as u32).sum::<u32>();
        // Gujarati, Hindi, Chinese, and an emoji. A row of empty boxes would be the same picture for different letters.
        let pairs = [("\u{a97}\u{ac1}\u{a9c}", "\u{aae}\u{ab9}\u{ac7}"), ("\u{939}\u{93f}\u{928}", "\u{926}\u{940}\u{92e}"), ("\u{4e2d}\u{6587}", "\u{65e5}\u{672c}"), ("\u{1f600}", "\u{1f4c1}")];
        for (a, b) in pairs {
            let (a, b) = (write_title(a, 400, 30, (83, 0), 1.0).expect("written"), write_title(b, 400, 30, (83, 0), 1.0).expect("written"));
            assert!(ink(&a) > 0 && ink(&b) > 0 && a.cover != b.cover);
        }
        assert!(*INTER, "our own font is loaded");
        let dc = unsafe { CreateCompatibleDC(None) };
        for (text, face) in [("Notes \u{2013} \u{e9}t\u{e9}.txt", "Inter"), ("\u{4e2d}\u{6587}", "Segoe UI")] {
            let text: Vec<u16> = text.encode_utf16().collect();
            let font = title_font(dc, &text, 1.0).expect("a font");
            let mut got = [0u16; 64];
            unsafe { GetTextFaceW(dc, Some(&mut got)) };
            assert!(sys::from_wide(&got).starts_with(face), "{}", sys::from_wide(&got));
            unsafe {
                SelectObject(dc, windows::Win32::Graphics::Gdi::GetStockObject(windows::Win32::Graphics::Gdi::SYSTEM_FONT));
                let _ = DeleteObject(font.into());
            }
        }
        let _ = unsafe { DeleteDC(dc) };
    }

    #[test]
    fn the_title_stands_at_the_left_beside_the_lights_or_is_cut() {
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let px = |n: f32| (n * scale).round() as i32;
            let (w, h, cover) = (px(600.0), px(30.0), px(138.0));
            for (side, margin) in [(Side::Left { lights: lights_wide(scale), cover }, 8.0), (Side::Cap { bar: px(28.0) }, 9.0)] {
                let (d, from) = (side.discs(w, h, scale), title_from(&side.discs(w, h, scale), scale));
                let green = d.x[2] + d.r;
                assert!((from as f32 - green - 15.0 * scale).abs() <= 0.5 && (from as f32 / scale - margin - 75.0).abs() <= 1.5, "{from} at {scale}");
                // A short one stands there whole, in every bar that has room for it.
                assert_eq!(title_place(w, from, cover, px(100.0), scale), Some((from, px(100.0))));
                assert_eq!(title_place(w, from, 0, px(480.0), scale), Some((from, px(480.0))));
                // A long one is cut: before the right edge, and before covered buttons.
                assert_eq!(title_place(w, from, 0, px(2000.0), scale), Some((from, w - px(13.0) - from)));
                assert_eq!(title_place(w, from, cover, px(2000.0), scale), Some((from, w - cover - px(8.0) - from)));
                assert_eq!(title_place(px(105.0), from, cover, px(100.0), scale), None);
                assert_eq!(title_place(w, from, cover, 0, scale), None);
                // A window that grows never shows less of it, and only a small one goes on over the cover.
                let mut before = 0;
                for wide in 100..500 {
                    let (w, got) = (px(wide as f32), title_place(px(wide as f32), from, cover, px(2000.0), scale));
                    let end = got.map_or(0, |(x, n)| x + n);
                    assert!(end >= before && end <= w - px(13.0), "{wide} at {scale}");
                    assert!(end <= w - cover || got.is_none_or(|g| g.1 <= px(80.0)), "{wide} at {scale}");
                    before = end;
                }
            }
        }
    }

    #[test]
    fn the_colour_under_a_strip_is_looked_up_beside_the_patch() {
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let px = |n: f32| (n * scale).round() as i32;
            for (wide, buttons) in [(120.0, 46.0), (120.0, 138.0), (160.0, 138.0), (170.0, 138.0), (200.0, 138.0), (900.0, 138.0), (900.0, 46.0)] {
                let at = Rect { x: 200, y: 300, w: px(wide), h: px(40.0) };
                let bar = px(28.0);
                let covered = Rect { x: at.x + at.w - px(buttons), y: at.y + bar, w: px(buttons), h: px(32.0) };
                let look = under_strip(at, bar, Some(covered), scale);
                let both = common(look, covered);
                assert!(both.w <= 0 || both.h <= 0, "{wide} at {scale}: {look:?} in {covered:?}");
                assert!(look.w >= px(6.0) - 1 && look.x > at.x && look.x + look.w < at.x + at.w, "{wide} at {scale}: {look:?}");
                assert!(look.y >= at.y + bar + caps::LINE, "not the line at the upper edge");
                assert_eq!(look.y > covered.y + covered.h, wide - buttons < 21.0, "{wide} at {scale}: below only where nothing is left beside them");
            }
            assert_eq!(under_strip(Rect { x: 0, y: 0, w: px(900.0), h: 60 }, 28, None, scale).x, (12.0 * scale) as i32);
        }
    }

    #[test]
    fn the_title_can_be_read_on_every_ground_and_has_the_grey_of_the_mac_where_that_is_enough() {
        let steps = || (0..=255u8).step_by(15);
        for ground in steps().flat_map(|r| steps().flat_map(move |g| steps().map(move |b| [r, g, b]))) {
            for front in [true, false] {
                assert!(contrast(ink(ground, front), ground) >= 4.5, "{ground:?} {front}");
            }
        }
        assert_eq!([true, false].map(|front| ink([255; 3], front)), [[0x4a, 0x4a, 0x4c], [0x75, 0x75, 0x79]]);
        assert_eq!([true, false].map(|front| ink([0x1e; 3], front)), [[0xdc, 0xdc, 0xde], [0x88, 0x88, 0x8c]]);
    }

    #[test]
    fn a_long_title_ends_with_an_ellipsis_inside_its_room() {
        let long = "A very long name of a document that nobody can read to its end ".repeat(4);
        let line = write_title(&long, 400, 30, (83, 0), 1.0).expect("written");
        assert_eq!((line.x, line.w), (82, 306));
        let short = write_title("Notes", 400, 30, (83, 0), 1.0).expect("written");
        let ink_at = |l: &Line, y: std::ops::Range<i32>| (0..l.w).filter(|x| y.clone().any(|y| l.cover[(y * l.w + x) as usize] > 60)).collect::<Vec<_>>();
        // On the Mac the first letter begins 15.7 right of the green light, which ends at 68 here.
        let first = ink_at(&short, 0..30).first().map(|x| short.x + x);
        assert!(first.is_some_and(|x| (83..=85).contains(&x)), "{first:?}");
        // The last thing written stands low: dots, no letters.
        let (all, low) = (ink_at(&line, 0..30), ink_at(&line, 17..30));
        assert_eq!(all.last(), low.last());
        assert!(all.last().is_some_and(|&x| x > 270 && x < line.w), "{all:?}");
        assert!(write_title("", 400, 30, (83, 0), 1.0).is_none());
        // `&` is a letter in a title.
        assert!(write_title("A & B", 400, 30, (83, 0), 1.0).expect("written").w > write_title("A B", 400, 30, (83, 0), 1.0).expect("written").w);
    }

    #[test]
    fn a_window_without_buttons_takes_nothing_from_its_siblings() {
        let now = Instant::now();
        let (mut first, second) = (Patience::default(), Patience::default());
        assert!(first.none(false, now) && first.none(false, now) && !first.none(false, now));
        assert!(first.rests(now) && first.rests(now + Duration::from_secs(59)) && !first.rests(now + Duration::from_secs(60)));
        assert!(!second.rests(now));
        let mut known = Patience::default();
        for _ in 0..9 {
            known.none(true, now);
        }
        assert!(!known.rests(now), "its place is known");
        known.anew();
        assert!((0..5).all(|_| known.silent()) && !known.silent());
    }

    #[test]
    fn many_wishes_are_folded() {
        let (now, ms) = (Instant::now(), Duration::from_millis);
        let mut all = Pace::default();
        let looks = (0..60).filter(|n| all.go(now + ms(n * 2000), ALL).is_none()).count();
        assert_eq!(looks, 4, "two minutes of a bar that always changes its colour");
        let mut names = Pace::default();
        assert_eq!(names.go(now, NAMES), None);
        assert_eq!(names.go(now + ms(100), NAMES), Some(ms(150)));
        assert_eq!(names.go(now + ms(250), NAMES), None);
    }

    /// Whether this Windows tells about a new order of windows, with two windows of the test that are never shown.
    #[test]
    fn a_new_order_of_windows_is_told() {
        thread_local!(static TOLD: Cell<u32> = const { Cell::new(0) });
        unsafe extern "system" fn told(_: HWINEVENTHOOK, _: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
            if h == unsafe { GetDesktopWindow() } {
                TOLD.set(TOLD.get() + 1);
            }
        }
        let _hook = Hook(unsafe { SetWinEventHook(EVENT_OBJECT_REORDER, EVENT_OBJECT_REORDER, None, Some(told), 0, 0, WINEVENT_OUTOFCONTEXT) });
        let new = || unsafe { CreateWindowExW(WS_EX_NOACTIVATE, w!("STATIC"), w!(""), WS_POPUP, 0, 0, 10, 10, None, None, None, None) }.expect("hidden");
        let (a, b) = (new(), new());
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        let _ = unsafe { SetWindowPos(a, Some(HWND_BOTTOM), 0, 0, 0, 0, flags) };
        let _ = unsafe { SetWindowPos(b, Some(a), 0, 0, 0, 0, flags) };
        let until = Instant::now() + Duration::from_millis(500);
        let mut m = MSG::default();
        while Instant::now() < until && TOLD.get() == 0 {
            let _ = unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) };
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(TOLD.get() >= 1);
        assert!(is_right_above(b, a) || is_right_above(a, b), "only what nobody sees is between them");
        for h in [a, b] {
            let _ = unsafe { DestroyWindow(h) };
        }
    }

    #[test]
    fn a_window_that_is_gone_gets_no_lights() {
        assert_eq!(start(Some(0x7fff_fff1)).err().as_deref(), Some("That window is gone."));
    }

    /// A PNG without compression, so that the test needs no other crate.
    fn png(w: u32, h: u32, rgb: &[u8]) -> Vec<u8> {
        let bit = |c: u32| if c & 1 == 1 { (c >> 1) ^ 0xedb8_8320 } else { c >> 1 };
        let crc = |d: &[u8]| !d.iter().fold(!0u32, |c, &b| (0..8).fold(c ^ b as u32, |c, _| bit(c)));
        let mut raw = Vec::new();
        for row in rgb.chunks((w * 3) as usize) {
            raw.push(0);
            raw.extend_from_slice(row);
        }
        let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), &v| {
            let a = (a + v as u32) % 65521;
            (a, (b + a) % 65521)
        });
        let mut data = vec![0x78, 1];
        let parts = raw.chunks(65535).count();
        for (i, part) in raw.chunks(65535).enumerate() {
            let n = part.len() as u16;
            data.push((i + 1 == parts) as u8);
            data.extend(n.to_le_bytes());
            data.extend((!n).to_le_bytes());
            data.extend_from_slice(part);
        }
        data.extend(((b << 16) | a).to_be_bytes());
        let mut head = Vec::new();
        head.extend(w.to_be_bytes());
        head.extend(h.to_be_bytes());
        head.extend([8, 2, 0, 0, 0]);
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        for (name, content) in [("IHDR", head), ("IDAT", data), ("IEND", Vec::new())] {
            let body = [name.as_bytes(), &content].concat();
            out.extend((content.len() as u32).to_be_bytes());
            out.extend_from_slice(&body);
            out.extend(crc(&body).to_be_bytes());
        }
        out
    }

    /// `LIGHTS_PNG=C:/folder/lights.png cargo test -p vt-win a_sheet_to_look_at`: scale 1, 1.5 and 2 side by side.
    #[test]
    fn a_sheet_to_look_at() {
        let Some(file) = std::env::var_os("LIGHTS_PNG") else { return };
        let light = Look { ground: [255, 255, 255], ..LOOK };
        let picture = Look { ground: [120, 90, 140], calm: false, ..LOOK };
        let over = |l: Look| Look { signs: true, ..l };
        let looks = [
            light,
            over(light),
            Look { zoomed: true, corner: false, ..over(light) },
            Look { has: [true, false, false], ..over(light) },
            Look { pressed: Some(2), ..over(light) },
            LOOK,
            over(LOOK),
            Look { pressed: Some(0), ..over(LOOK) },
            Look { has: [true, true, false], ..over(LOOK) },
            picture,
            over(picture),
            Look { front: false, ..light },
            Look { front: false, ..LOOK },
            Look { side: LEFT, ..light },
            Look { side: LEFT, front: false, ..LOOK },
        ];
        let (w, h) = (1000usize, looks.len() * 80);
        let mut sheet = vec![0u8; w * h * 3];
        for (row, look) in looks.iter().enumerate() {
            for y in 0..80 {
                for x in 0..w {
                    let c = if look.calm { look.ground } else { [(x / 4) as u8, 90, 255 - (x / 4) as u8] };
                    sheet[((row * 80 + y) * w + x) * 3..][..3].copy_from_slice(&c);
                }
            }
            let mut left = 20;
            for scale in [1.0, 1.25, 1.5, 2.0f32] {
                let (pw, ph) = ((138.0 * scale) as usize, (32.0 * scale) as usize);
                let part = |n: f32| (n * scale) as i32;
                let side = if look.side == LEFT { Side::Left { lights: part(85.0), cover: part(40.0) } } else { Side::Right };
                let p = paint(pw as i32, ph as i32, &Look { side, ..*look }, scale);
                for (i, c) in p.as_chunks::<4>().0.iter().enumerate() {
                    let at = ((row * 80 + 8 + i / pw) * w + left + i % pw) * 3;
                    for k in 0..3 {
                        let under = sheet[at + k] as u32 * (255 - c[3] as u32) / 255;
                        sheet[at + k] = (c[2 - k] as u32 + under).min(255) as u8;
                    }
                }
                left += pw + 40;
            }
        }
        std::fs::write(&file, png(w as u32, h as u32, &sheet)).expect("the picture is written");
        bars_to_look_at(std::path::Path::new(&file));
        small_bars_to_look_at(std::path::Path::new(&file));
        strips_to_look_at(std::path::Path::new(&file));
        buttons_to_look_at(std::path::Path::new(&file));
    }

    /// Drawn corners, and beside each what is covered: at the left as the program draws it, at the right with the patch.
    fn buttons_to_look_at(file: &std::path::Path) {
        use caps::tests::{corner, other_corners, DARK};
        let mut all = vec![corner(1.0, DARK, 46.0, 16.0, false), corner(1.5, DARK, 28.0, 11.0, true), corner(2.0, ([243, 243, 245], [60, 62, 68]), 40.0, 20.0, false)];
        all.extend(other_corners(1.5, DARK).into_iter().map(|(_, p, _)| p));
        let (wide, mut sheet) = (840i32, Vec::new());
        for p in all {
            let (rgba, found) = (p.rgba(), caps::signs(&p.rgba(), p.w, p.h, p.scale));
            let cover = found.map(|s| caps::cover(p.w, p.h, s.ground, Some((Rect { x: p.w - s.wide, y: s.top, w: s.wide, h: s.high }, s.ground)), 7.0 * p.scale));
            for (y, x) in (-10..p.h).flat_map(|y| (0..wide).map(move |x| (y, x))) {
                let (left, right) = (x - 10, x - 430);
                let mut c = [40u8, 140, 110];
                if y >= 0 && ((0..p.w).contains(&left) || (0..p.w).contains(&right)) {
                    let at = ((y * p.w + if right >= 0 { right } else { left }) * 4) as usize;
                    c = [rgba[at], rgba[at + 1], rgba[at + 2]];
                    if let Some(o) = cover.as_ref().filter(|o| right >= 0 && o[at + 3] == 255) {
                        c = [o[at + 2], o[at + 1], o[at]];
                    }
                }
                sheet.extend(c);
            }
        }
        let h = sheet.len() / (wide as usize * 3);
        std::fs::write(file.with_file_name("buttons.png"), png(wide as u32, h as u32, &sheet)).expect("the picture is written");
    }

    /// Strips with the upper part of their window on a loud ground: is there a seam, are the corners whole?
    fn strips_to_look_at(file: &std::path::Path) {
        let (wide, mut sheet) = (1000i32, Vec::new());
        for (scale, ground, front, calm) in [(1.0f32, [243u8, 243, 243], true, true), (1.5, [243, 243, 243], false, true), (1.5, [32, 33, 36], true, true), (2.0, [18, 18, 18], true, true), (1.5, [96, 60, 140], true, false)] {
            let px = |n: f32| (n * scale).round() as i32;
            let (w, h, bar, high) = (wide - 40, px(40.0), px(28.0), px(90.0));
            let mut p = paint(w, h, &Look { ground, front, side: Side::Cap { bar }, ..LOOK }, scale);
            if !calm {
                caps::hairline(&mut p, w, bar, scale, caps::is_dark(ground));
            }
            if let Some(line) = write_title("Inbox - Example", w, bar, (title_from(&Side::Cap { bar }.discs(w, h, scale), scale), 0), scale) {
                lay(&mut p, w, &line, ink(ground, front));
            }
            let buttons = Rect { x: w - px(138.0), y: 0, w: px(138.0), h: px(32.0) };
            let cover = caps::cover(w, buttons.h, ground, Some((buttons, if calm { ground } else { [120, 80, 160] })), 7.0 * scale);
            for (y, x) in (0..high + 20).flat_map(|y| (0..wide).map(move |x| (y, x))) {
                let (x, y) = (x - 20, y - 10);
                let mut c = [40u32, 140, 110];
                let over = |c: &mut [u32; 3], p: &[u8]| *c = [2, 1, 0].map(|i| p[i] as u32 + c[2 - i] * (255 - p[3] as u32) / 255);
                if (0..w).contains(&x) && (0..h).contains(&y) {
                    over(&mut c, &p[((y * w + x) * 4) as usize..][..4]);
                }
                // The window itself, with its round upper corners, and the patch on its buttons.
                let (r, down) = (px(8.0) as f32, y - bar);
                let away = (x as f32 + 0.5).min(w as f32 - x as f32 - 0.5);
                let inside = away >= r || down as f32 + 0.5 >= r || (r - away).hypot(r - down as f32 - 0.5) <= r;
                if (0..w).contains(&x) && down >= 0 && y < high && inside {
                    c = ground.map(u32::from);
                    // The accent line of Chromium, and its buttons in a loud colour: neither may be seen.
                    if down == 0 {
                        c = [0, 120, 215];
                    }
                    if down < buttons.h {
                        if x >= buttons.x {
                            c = [255, 0, 255];
                        }
                        over(&mut c, &cover[((down * w + x) * 4) as usize..][..4]);
                    }
                }
                sheet.extend(c.map(|v| v.min(255) as u8));
            }
        }
        let h = sheet.len() / (wide as usize * 3);
        std::fs::write(file.with_file_name("strips.png"), png(wide as u32, h as u32, &sheet)).expect("the picture is written");
    }

    /// Title bars of small windows, 90 to 260 css px wide. Under them, in blue, the buttons of Windows: nothing of it may be seen.
    fn small_bars_to_look_at(file: &std::path::Path) {
        let (w, h) = (1344usize, 4 * 64usize);
        let mut sheet = [128u8, 128, 134].repeat(w * h);
        for (row, (dark, front)) in [(false, true), (false, false), (true, true), (true, false)].into_iter().enumerate() {
            let [_, r, g, b] = frames::bar_colour(dark).to_be_bytes();
            let mut left = 8;
            for (wide, buttons) in [(90, 46), (118, 138), (160, 138), (222, 138), (260, 138)] {
                let (pw, ph) = (wide * 3 / 2, 45);
                let side = side_of(pw, buttons * 3 / 2, 1.5);
                let mut p = paint(pw, ph, &Look { ground: [r, g, b], front, side, edge: 1, ..LOOK }, 1.5);
                if let Some(line) = write_title("Calculator", pw, ph, (title_from(&side.discs(pw, ph, 1.5), 1.5), buttons * 3 / 2), 1.5) {
                    lay(&mut p, pw, &line, ink([r, g, b], front));
                }
                for (i, c) in p.as_chunks::<4>().0.iter().enumerate() {
                    let (x, y) = (i % pw as usize, i / pw as usize);
                    let under = if x as i32 >= pw - buttons * 3 / 2 { [40, 90, 255] } else { [r, g, b] };
                    let at = ((row * 64 + 10 + y) * w + left + x) * 3;
                    for k in 0..3 {
                        sheet[at + k] = (c[2 - k] as u32 + under[k] as u32 * (255 - c[3] as u32) / 255).min(255) as u8;
                    }
                }
                left += pw as usize + 12;
            }
        }
        std::fs::write(file.with_file_name("small.png"), png(w as u32, h as u32, &sheet)).expect("the picture is written");
    }

    /// Whole title bars with their titles, beside the other sheet.
    fn bars_to_look_at(file: &std::path::Path) {
        let (w, mut sheet) = (900i32, Vec::new());
        for (scale, title) in [(1.0f32, "Untitled - Notepad"), (1.5, "Quarter report.txt - Notepad"), (1.5, "A long name of a document that has no room in a bar this wide, whatever is done about it, so it is cut"), (2.0, "Force Quit Applications"), (1.5, "\u{a97}\u{ac1}\u{a9c}\u{ab0}\u{abe}\u{aa4}\u{ac0}  \u{939}\u{93f}\u{928}\u{94d}\u{926}\u{940}  \u{4e2d}\u{6587}  \u{1f600}.txt")] {
            for (dark, front) in [(false, true), (false, false), (true, true), (true, false)] {
                let h = (30.0 * scale) as i32;
                let part = |n: f32| (n * scale) as i32;
                let [_, r, g, b] = frames::bar_colour(dark).to_be_bytes();
                let side = Side::Left { lights: part(85.0), cover: part(138.0) };
                let mut p = paint(w, h, &Look { ground: [r, g, b], front, side, corner: false, ..LOOK }, scale);
                if let Some(line) = write_title(title, w, h, (title_from(&side.discs(w, h, scale), scale), part(138.0)), scale) {
                    lay(&mut p, w, &line, ink([r, g, b], front));
                }
                for c in p.as_chunks::<4>().0 {
                    let left = 255 - c[3] as u32;
                    sheet.extend([(c[2], r), (c[1], g), (c[0], b)].map(|(o, u)| (o as u32 + u as u32 * left / 255).min(255) as u8));
                }
            }
        }
        let h = sheet.len() / (w as usize * 3);
        std::fs::write(file.with_file_name("titles.png"), png(w as u32, h as u32, &sheet)).expect("the picture is written");
    }
}

/// Faults that a checker found on the first strips. Each of these failed before it was mended.
#[cfg(test)]
mod round1 {
    use super::*;
    use crate::caps::tests::{normal_of, own_bar, pump, stand_in, unseen_desk, FIRM, PLAIN};

    const PLACE: Rect = Rect { x: 200, y: 300, w: 1200, h: 500 };

    fn rect(h: HWND) -> Rect {
        rect_of(h).expect("a place")
    }
    fn is_big(h: HWND) -> bool {
        unsafe { IsZoomed(h) }.as_bool()
    }
    fn go(h: HWND, r: Rect) {
        let _ = unsafe { SetWindowPos(h, None, r.x, r.y, r.w, r.h, SWP_NOZORDER | SWP_NOACTIVATE) };
    }
    fn work(h: HWND) -> Rect {
        sized(sys::monitor_rects(sys::monitor_of(h)).expect("a screen").1)
    }
    fn overlay_of(h: HWND) -> Overlay {
        let instance = unsafe { GetModuleHandleW(None) }.expect("this program");
        register(instance.into());
        let mut o = Overlay::new(new_window(instance.into()).expect("a window"), h, sys::window_ids(h));
        (o.strips, o.trial, o.front) = (true, true, true);
        o
    }
    /// Looks as the timers would, until it is settled.
    fn settle(o: &mut Overlay) -> Place {
        for _ in 0..8 {
            if let Some(p) = o.crown(o.target, measure(o.target).expect("measured")) {
                let r = rect(o.target);
                (o.place, o.size) = (Some(p), (r.w, r.h));
                return p;
            }
            pump(310);
        }
        panic!("it never settles");
    }
    /// Mac_into_pc is gone without a word: what it has changed stays.
    fn crash(mut o: Overlay) {
        o.crowned = false;
        drop(o);
    }
    /// The first of the two is in front of the other one.
    fn in_front(a: HWND, b: HWND) -> bool {
        let all = windows_list::top_level();
        all.iter().position(|w| *w == a) < all.iter().position(|w| *w == b)
    }
    fn end(all: &[HWND]) {
        for h in all {
            let _ = unsafe { DestroyWindow(*h) };
        }
    }

    #[test]
    fn a_the_line_at_the_upper_edge_is_covered_over_the_full_width() {
        unseen_desk(None);
        let _px = sys::PhysicalPixels::enter();
        let h = stand_in(PLACE, false, FIRM);
        CREW.set(Some(Crew::new(Some(h)).expect("a crew").with_strips()));
        let guard = Guard;
        let patch = || CREW.with_borrow(|c| c.as_ref().and_then(|c| c.overlays[0].patch.as_ref().filter(|p| p.shown).map(|p| p.hwnd)));
        for wide in [1200, 900] {
            go(h, Rect { w: wide, ..PLACE });
            pump(900);
            let (p, seen) = (rect(patch().expect("a patch")), caps::measured(sys::raw(h)).expect("measured").seen);
            assert_eq!((p.x, p.y, p.w), (seen.x, seen.y, seen.w));
        }
        drop(guard);
        end(&[h]);
    }

    #[test]
    fn c1_a_minimised_window_opens_where_it_was() {
        unseen_desk(None);
        let _px = sys::PhysicalPixels::enter();
        for crashed in [false, true] {
            for whole in [false, true] {
                let h = stand_in(PLACE, false, FIRM);
                let room = work(h);
                // At the upper edge, and once as high as the screen.
                let before = Rect { y: room.y, h: if whole { room.h } else { 500 }, ..PLACE };
                go(h, before);
                let mut o = overlay_of(h);
                settle(&mut o);
                assert_ne!(rect(h), before);
                let _ = unsafe { ShowWindow(h, SW_SHOWMINNOACTIVE) };
                if crashed {
                    crash(o);
                    caps::restore();
                } else {
                    drop(o);
                }
                assert!(iconic(h), "it stays down");
                let _ = unsafe { ShowWindow(h, SW_SHOWNOACTIVATE) };
                assert_eq!(rect(h), before, "crashed {crashed}, whole {whole}");
                end(&[h]);
            }
        }
    }

    #[test]
    fn c4_a_slow_fight_ends_too() {
        let (start, ms) = (Instant::now(), Duration::from_millis);
        for gap in [800, 2000, 9000] {
            let mut f = caps::Fight::default();
            let turns: Vec<_> = (0..20).map(|n| f.go(start + ms(n * gap))).collect();
            assert_eq!(turns.iter().filter(|t| **t == caps::Turn::Now).count(), 6, "every {gap} ms");
            assert!(f.lost());
        }
    }

    #[test]
    fn c4_a_program_that_was_given_up_has_a_strip_wherever_there_is_room() {
        unseen_desk(None);
        let _px = sys::PhysicalPixels::enter();
        let h = stand_in(PLACE, false, PLAIN);
        let (mut o, up) = (overlay_of(h), Rect { y: work(h).y, ..PLACE });
        let mut told = 0;
        go(h, up);
        let p = loop {
            if let Some(p) = o.crown(h, measure(h).expect("measured")) { break p; }
            told += 1;
            assert!(told < 12, "it never ends");
            pump(310);
            go(h, up); // back again, each time
        };
        assert!(p.side == Side::Right && o.fight.lost() && rect(h) == up, "{told} {p:?}");
        go(h, PLACE);
        assert!(settle(&mut o).is_cap() && rect(h) == PLACE, "there is room: at the left, and nobody moves it");
        go(h, up);
        assert!(settle(&mut o).side == Side::Right && rect(h) == up, "no second fight");
        // The user puts it there himself.
        o.on_event(EVENT_SYSTEM_MOVESIZEEND);
        assert!(settle(&mut o).is_cap() && rect(h).y > up.y, "{:?}", rect(h));
        drop(o);
        assert_eq!(rect(h), up, "taken back as ever");
        end(&[h]);
    }

    #[test]
    fn c4_a_small_window_with_its_own_bar_has_its_lights_at_the_left_too() {
        unseen_desk(None);
        let _px = sys::PhysicalPixels::enter();
        let h = stand_in(PLACE, false, PLAIN);
        let scale = unsafe { GetDpiForWindow(h) }.max(96) as f32 / 96.0;
        let small = Rect { w: (160.0 * scale) as i32, ..PLACE };
        go(h, small);
        let mut o = overlay_of(h);
        let p = settle(&mut o);
        let d = p.side.discs(p.w, p.h, p.scale);
        assert!(p.is_cap() && rect(h) == small, "{p:?}");
        assert!(d.x[0] < p.w as f32 / 3.0 && d.x[2] + d.r < p.w as f32, "all three on it, from the left");
        drop(o);
        end(&[h]);
    }

    /// A program with its own bar and nothing on it but a close button, 46 x 32.
    unsafe extern "system" fn only_close(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match msg {
            WM_NCCALCSIZE => LRESULT(0),
            WM_NCHITTEST => {
                let (r, scale) = (rect(h), unsafe { GetDpiForWindow(h) }.max(96) as f32 / 96.0);
                let (x, y) = (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32);
                let (right, down) = ((r.x + r.w - x) as f32 / scale, (y - r.y) as f32 / scale);
                let hit = if down >= 32.0 { HTCLIENT } else if (0.0..46.0).contains(&right) { HTCLOSE } else { HTCAPTION };
                LRESULT(hit as isize)
            }
            _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
        }
    }
    /// A shown window of this class, so many css px wide, and the scale of its screen.
    fn small_window(class: PCWSTR, style: WINDOW_STYLE, wide: i32) -> (HWND, f32) {
        let h = unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), class, w!("Calculator"), style, 200, 300, 400, 300, None, None, None, None) }.expect("a window");
        let scale = unsafe { GetDpiForWindow(h) }.max(96) as f32 / 96.0;
        go(h, Rect { x: 200, y: 300, w: (wide as f32 * scale) as i32, h: 300 });
        let _ = unsafe { ShowWindow(h, SW_SHOWNOACTIVATE) };
        (h, scale)
    }
    /// The whole way as in life: look, wait, look.
    fn look_on(o: &mut Overlay) {
        for _ in 0..8 {
            o.look_at(o.target);
            if o.shown {
                return;
            }
            pump(310);
        }
    }

    #[test]
    fn a_program_with_only_a_close_button_has_its_lights_at_the_left_and_a_patch_as_wide_as_that_button() {
        unseen_desk(None);
        let _px = sys::PhysicalPixels::enter();
        let class = WNDCLASSW { lpfnWndProc: Some(only_close), lpszClassName: w!("MacIntoPcOnlyClose"), ..Default::default() };
        unsafe { RegisterClassW(&class) };
        for wide in [110, 122, 140, 158, 200, 400] {
            let (h, scale) = small_window(class.lpszClassName, WS_POPUP | WS_CAPTION | WS_SYSMENU, wide);
            let mut o = overlay_of(h);
            look_on(&mut o);
            if wide < 120 {
                assert!(!o.shown && o.patch.is_none(), "{wide}: no strip, and the lights would be more than half of it");
            } else {
                let p = o.place.expect("a place");
                let d = p.side.discs(p.w, p.h, p.scale);
                assert!(o.shown && p.is_cap() && d.x[2] + d.r < 72.0 * scale, "{wide}: {p:?}");
                let patch = o.patch.as_ref().and_then(|q| q.places(rect(h), &p).1).expect("a patch");
                assert!((patch.w as f32 / scale - 46.0).abs() <= 1.0, "{wide}: {patch:?}");
            }
            // A program that gets no strip has them over its button, where that is no more than half of the window.
            drop(o);
            let mut o = overlay_of(h);
            o.strips = false;
            look_on(&mut o);
            let place = measure(h).ok().and_then(|p| widened(p, rect(h)));
            assert_eq!(place.map(|p| p.w), (wide >= 162).then(|| least_width(scale)), "{wide}");
            drop(o);
            end(&[h]);
        }
    }

    #[test]
    fn a_small_title_bar_has_our_title_also_when_nobody_colours_it() {
        unseen_desk(None);
        let _px = sys::PhysicalPixels::enter();
        let (h, scale) = small_window(w!("STATIC"), WS_OVERLAPPEDWINDOW, 200);
        let mut o = overlay_of(h);
        let wide = |o: &mut Overlay, css: f32| {
            go(h, Rect { x: 200, y: 300, w: (css * scale) as i32, h: 300 });
            o.follow();
        };
        look_on(&mut o);
        assert!(o.shown && o.place.is_some_and(|p| p.is_left()) && frames::bar_of(sys::raw(h)).is_none());
        assert!(o.dark.is_some() && o.written && o.title == "Calculator", "both pieces meet: {:?}", o.place);
        // Larger: the title of Windows can be seen again, so there may be no second one. And small again.
        wide(&mut o, 500.0);
        assert!(o.shown && o.dark.is_none() && !o.written);
        let _ = unsafe { SetWindowTextW(h, w!("Clock")) };
        wide(&mut o, 200.0);
        assert!(o.shown && o.dark.is_some() && o.written && o.title == "Clock");
        look_on(&mut o);
        assert!(o.written);
        // Too small for a title.
        wide(&mut o, 140.0);
        look_on(&mut o);
        assert!(o.shown && o.title == "Clock");
        drop(o);
        end(&[h]);
    }

    #[test]
    fn c5_restore_leaves_a_window_alone_that_has_moved_since() {
        unseen_desk(None);
        let _px = sys::PhysicalPixels::enter();
        let (large, moved) = (stand_in(PLACE, true, FIRM), stand_in(Rect { y: 0, ..PLACE }, false, FIRM));
        for h in [large, moved] {
            let mut o = overlay_of(h);
            settle(&mut o);
            crash(o);
        }
        // The first one is somewhere else now, the second one was pulled along the upper edge.
        let (a, b) = (Rect { x: 333, y: 444, w: 700, h: 400 }, Rect { x: 500, ..rect(moved) });
        go(large, a);
        go(moved, b);
        caps::restore();
        assert_eq!((rect(large), is_big(large), rect(moved)), (a, false, b));
        assert!([large, moved].into_iter().all(|h| caps::mark_of(h).is_none() && !caps::zoomed(sys::raw(h))));
        end(&[large, moved]);
    }

    #[test]
    fn c6_the_order_of_the_windows_stays() {
        unseen_desk(None);
        let _px = sys::PhysicalPixels::enter();
        let back = stand_in(PLACE, true, FIRM);
        let middle = stand_in(PLACE, true, FIRM);
        let front = stand_in(Rect { x: 300, ..PLACE }, false, PLAIN);
        for h in [middle, front] {
            let _ = unsafe { SetWindowPos(h, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        }
        let order = || (in_front(front, middle), in_front(middle, back));
        assert_eq!(order(), (true, true));
        for crashed in [true, false] {
            let mut all = Vec::new();
            for h in [middle, back] {
                let mut o = overlay_of(h);
                o.front = false;
                settle(&mut o);
                all.push(o);
            }
            assert_eq!((order(), is_big(back), is_big(middle)), ((true, true), false, false), "putting on");
            if crashed {
                all.into_iter().for_each(crash);
                caps::restore();
            } else {
                all.into_iter().rev().for_each(drop);
            }
            assert_eq!((order(), is_big(back), is_big(middle)), ((true, true), true, true), "taking back, crashed {crashed}");
        }
        end(&[back, middle, front]);
    }

    #[test]
    fn d_a_program_that_was_closed_while_large_opens_as_a_large_one() {
        unseen_desk(None);
        let _px = sys::PhysicalPixels::enter();
        // A kind of window of its own: other tests run at the same time.
        let open = |class: PCWSTR, at: Rect| unsafe {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(own_bar), lpszClassName: class, ..Default::default() });
            let h = CreateWindowExW(WINDOW_EX_STYLE(0), class, w!("Again"), WS_OVERLAPPEDWINDOW, at.x, at.y, at.w, at.h, None, None, None, None).expect("a window");
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            h
        };
        let first = open(w!("MacIntoPcAgain"), PLACE);
        let mut o = overlay_of(first);
        settle(&mut o);
        o.click(2);
        settle(&mut o);
        let large = rect(first);
        assert!(caps::zoomed(sys::raw(first)) && large != PLACE);
        // Closed: the program has seen a normal window of this size, and opens the next one there.
        end(&[first]);
        drop(o);
        for (class, known) in [(w!("MacIntoPcAgain"), true), (w!("MacIntoPcNeverSeen"), false)] {
            let h = open(class, Rect { x: large.x + 1, ..large });
            let mut o = overlay_of(h);
            settle(&mut o);
            assert!(caps::zoomed(sys::raw(h)), "known {known}");
            o.click(2);
            let (now, room) = (rect(h), work(h));
            assert!(if known { now == PLACE } else { (now.w - room.w * 3 / 4).abs() < 40 && now.h < room.h * 4 / 5 }, "{now:?}");
            o.click(2);
            settle(&mut o);
            drop(o);
            assert!(is_big(h) && normal_of(h) != large, "maximised when all is taken back");
            end(&[h]);
        }
        // Somebody who makes a window that large later on has just a window that large.
        let h = open(w!("MacIntoPcAgain"), PLACE);
        let mut o = overlay_of(h);
        settle(&mut o);
        go(h, large);
        settle(&mut o);
        assert!(!caps::zoomed(sys::raw(h)));
        drop(o);
        end(&[h]);
    }

    #[test]
    fn nothing_floats_over_a_window_under_a_veil() {
        let _one = crate::folders::ONE.lock().unwrap_or_else(|e| e.into_inner());
        use crate::folders::{is_veiled, lift, veil};
        unseen_desk(None);
        let _px = sys::PhysicalPixels::enter();
        for strips in [true, false] {
            let h = stand_in(PLACE, false, FIRM);
            let raw = sys::raw(h);
            assert!(veil(raw) && is_veiled(raw) && unseen(h));
            let mut crew = Crew::new(Some(h)).expect("a crew");
            // On a desktop that is not on the screen no colour can be seen, and without one there are no lights.
            crew.overlays[0].ground = Some(([243; 3], true));
            CREW.set(Some(if strips { crew.with_strips() } else { crew }));
            let guard = Guard;
            let seen = || CREW.with_borrow(|c| c.as_ref().is_some_and(|c| c.overlays[0].shown));
            let wait = |ms: u64, end: &dyn Fn() -> bool| {
                let begin = Instant::now();
                while !end() && begin.elapsed() < Duration::from_millis(ms) {
                    pump(20);
                }
                end()
            };
            // It is veiled for longer than all looks at a program that does not answer. Its time is given to it again and again.
            for _ in 0..14 {
                assert!(veil(raw), "strips {strips}");
                pump(500);
                assert!(!seen() && rect(h) == PLACE, "strips {strips}");
            }
            // Lifted, and nobody took it over.
            lift(raw);
            assert!(wait(500, &|| !is_veiled(raw)), "the mark goes");
            assert!(wait(2000, &seen), "strips {strips}");
            // Veiled while they are there: gone with the next look, and back afterwards.
            assert!(veil(raw));
            CREW.with_borrow_mut(|c| {
                let o = &mut c.as_mut().expect("a crew").overlays[0];
                o.front = true; // only then it has this timer
                o.tick();
            });
            assert!(!seen(), "strips {strips}");
            lift(raw);
            assert!(wait(500, &|| !is_veiled(raw)) && wait(2000, &seen), "strips {strips}");
            drop(guard);
            end(&[h]);
        }
    }
}
