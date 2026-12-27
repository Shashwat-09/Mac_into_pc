//! Small windows over the desktop and its widgets, on the thread of the desktop: what is in the hand, a sentence, the view options, the tile, a hint.
//! They only draw what they are given and pass the mouse on. Each is made when it is first needed.
use super::face::Msg;
use vt_draw::{Canvas, Face, Input, Look2, Name, Sheet, R};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Hand, Say, Options, Tile, Hint }
pub type Draws = Box<dyn Fn(&mut Canvas) + Send>;
/// Its names, made when a screen reader asks for them.
pub type Says = Box<dyn Fn() -> Vec<Name> + Send>;
/// What such a window shows from now on.
pub struct New(pub Draws, pub Says);
/// `down`: the left button was pressed here.
struct Slip { kind: Kind, desk: Sheet<Msg>, draws: Option<Draws>, says: Says, down: bool }
impl Face for Slip {
    type Msg = New;
    fn paint(&mut self, c: &mut Canvas, _: f64) -> bool { if let Some(d) = &self.draws { d(c); } false }
    fn input(&mut self, i: Input, _: &Sheet<New>) {
        match i { Input::Down { button: 0, .. } => self.down = true, Input::Up { button: 0, .. } | Input::Lost => self.down = false, _ => {} }
        self.desk.send(Msg::Slip(self.kind, i));
    }
    fn told(&mut self, n: New, s: &Sheet<New>) { (self.draws, self.says) = (Some(n.0), n.1); s.redraw(); }
    fn names(&self) -> Vec<Name> { (self.says)() }
    fn message(&mut self, m: u32, w: usize, l: isize, _: &Sheet<New>) -> Option<isize> {
        if m == WM_WINDOWPOSCHANGING { keep(l); }
        // The button came up where nobody heard it: the slider does not stay at the mouse.
        if m == WM_MOUSEMOVE && w & 1 == 0 && std::mem::take(&mut self.down) { self.desk.send(Msg::Slip(self.kind, Input::Lost)); }
        None
    }
}

/// One of them. `at`: where it is on the screen, css px, and whether it shows.
pub struct Held { kind: Kind, sheet: Option<Sheet<New>>, pub at: Option<R> }
impl Held {
    pub fn new(kind: Kind) -> Held { Held { kind, sheet: None, at: None } }
    /// `origin`: the corner of the screen in pixels.
    pub fn show(&mut self, desk: &Sheet<Msg>, origin: (i32, i32), at: R, draws: Draws, says: Says) {
        if self.sheet.as_ref().is_none_or(|s| s.hwnd() == 0) {
            let through = !matches!(self.kind, Kind::Options | Kind::Tile);
            let (kind, d) = (self.kind, desk.clone());
            let look = Look2 { title: "Mac_into_pc desktop", topmost: false, through, focusable: false, class: "MacIntoPcDeskSlip" };
            match desk.beside(look, move |_| Slip { kind, desk: d, draws: None, says: Box::new(Vec::new), down: false }) {
                Ok(s) => { s.lean(true); self.sheet = Some(s); }
                Err(e) => return crate::state::log(&e),
            }
        }
        let Some(s) = self.sheet.clone() else { return };
        s.send(New(draws, says));
        self.place(desk, origin, at);
        above(s.hwnd(), HWND(desk.hwnd() as _));
        s.show(true);
    }
    /// The same picture at another place.
    pub fn place(&mut self, desk: &Sheet<Msg>, (x, y): (i32, i32), at: R) {
        let Some(s) = &self.sheet else { return };
        let k = desk.scale();
        let px = |v: f32| (v * k).round() as i32;
        s.place(x + px(at.x), y + px(at.y), px(at.w), px(at.h));
        self.at = Some(at);
    }
    pub fn hide(&mut self) { if self.at.take().is_some() { if let Some(s) = &self.sheet { s.show(false); } } }
    pub fn close(&mut self) { self.at = None; if let Some(s) = self.sheet.take() { s.close(); } }
}

fn owner(h: HWND) -> Option<HWND> { unsafe { GetWindow(h, GW_OWNER) }.ok().filter(|o| !o.is_invalid()) }
/// Right above the desktop and all that belongs to it, under the programs; nothing becomes active.
fn above(slip: isize, desk: HWND) {
    let h = HWND(slip as _);
    let up = |h: HWND| unsafe { GetWindow(h, GW_HWNDPREV) }.ok().filter(|o| !o.is_invalid());
    unsafe {
        if owner(h) != Some(desk) { SetWindowLongPtrW(h, GWLP_HWNDPARENT, desk.0 as isize); }
        let mut next = up(desk);
        // The order may change while we walk along it: never for ever.
        for _ in 0..300 { match next { Some(o) if o == h || owner(o) == Some(desk) => next = up(o), _ => break } }
        // Behind one that is always on top ours would become so too.
        let after = next.filter(|o| GetWindowLongPtrW(*o, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0).unwrap_or(HWND_TOP);
        let _ = SetWindowPos(h, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    }
}
/// For WM_WINDOWPOSCHANGING. `ShowWindow` puts a window before all others, over the programs: ours come where they were laid. Whoever shows and lays in one
/// step also says where it stands, and may.
pub fn comes_where_it_lies(l: isize) {
    if l == 0 { return; }
    let p = unsafe { &mut *(l as *mut WINDOWPOS) };
    if p.flags.contains(SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE) { p.flags |= SWP_NOZORDER; }
}
/// Only we and its owner change its place in the order, and both say that nothing becomes active.
fn keep(l: isize) {
    if l == 0 { return; }
    comes_where_it_lies(l);
    let p = unsafe { &mut *(l as *mut WINDOWPOS) };
    if !p.flags.contains(SWP_NOZORDER) && !p.flags.contains(SWP_NOACTIVATE) { p.flags |= SWP_NOZORDER | SWP_NOACTIVATE; }
}
