//! Files from outside, held over the dock and let go: IDropTarget on the window of the dock. What takes them says `Dock::goal`. The rules of drops.rs
//! hold here too: a program that only lets us copy keeps its file, the right button and Alt do nothing, and nobody is told "moved".
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use vt_draw::Sheet;
use windows::core::{implement, w, Ref};
use windows::Win32::Foundation::{HWND, POINT, POINTL, S_OK};
use windows::Win32::System::Com::{CoCreateInstance, IDataObject, CLSCTX_INPROC_SERVER, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::{MK_CONTROL, MK_RBUTTON, MK_SHIFT, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::{CLSID_DragDropHelper, DragQueryFileW, IDropTargetHelper, HDROP};

use super::Msg;
use crate::state::log;

thread_local! { static TAKES: Cell<bool> = const { Cell::new(false) }; static PLACE: Cell<(i32, i32, f64)> = const { Cell::new((0, 0, 1.)) }; }
/// Whether the icon under the mouse takes these files: the sign at the pointer follows with the next move, and Windows repeats itself while it rests.
pub fn say(takes: bool) { TAKES.set(takes); }
/// Where the room of the dock begins on the screen, and the scale.
pub fn place(x: i32, y: i32, k: f64) { PLACE.set((x, y, k)); }

/// As long as this lives the window takes files.
pub struct Hold(isize);
impl Hold {
    pub fn new(s: Sheet<Msg>) -> Hold {
        let h = s.hwnd();
        unsafe {
            let _ = OleInitialize(None);
            let target: IDropTarget = Target { h, s, files: RefCell::default(), may: Cell::new(DROPEFFECT_NONE), lasting: Cell::new(true), picture: CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok() }.into();
            if let Err(e) = RegisterDragDrop(HWND(h as _), &target) { log(&format!("the dock takes no files: {e}")); }
        }
        Hold(h)
    }
}
impl Drop for Hold { fn drop(&mut self) { unsafe { let _ = RevokeDragDrop(HWND(self.0 as _)); } } }

#[implement(IDropTarget)]
struct Target { h: isize, s: Sheet<Msg>, files: RefCell<Vec<String>>, may: Cell<DROPEFFECT>, /** they do not go when we return */ lasting: Cell<bool>, picture: Option<IDropTargetHelper> }

/// None: nothing happens. Else whether they are to be copied.
fn word(may: DROPEFFECT, keys: MODIFIERKEYS_FLAGS) -> Option<bool> {
    const ALT: u32 = 0x20;
    let (ctrl, shift) = (keys.contains(MK_CONTROL), keys.contains(MK_SHIFT));
    if keys.0 & ALT != 0 || (ctrl && shift) { return None; }
    match (may.contains(DROPEFFECT_COPY), may.contains(DROPEFFECT_MOVE)) { (false, false) => None, (true, false) => Some(true), (false, true) => Some(false), _ => Some(ctrl) }
}
fn listed(data: &IDataObject) -> Vec<String> {
    let f = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
    let Ok(mut m) = (unsafe { data.GetData(&f) }) else { return vec![] };
    let mut out = vec![];
    if m.tymed == TYMED_HGLOBAL.0 as u32 {
        unsafe {
            let all = HDROP(m.u.hGlobal.0);
            for i in 0..DragQueryFileW(all, u32::MAX, None) {
                let mut name = vec![0u16; DragQueryFileW(all, i, None) as usize + 1];
                let n = DragQueryFileW(all, i, Some(&mut name)) as usize;
                if n > 0 { out.push(String::from_utf16_lossy(&name[..n])); }
            }
        }
    }
    unsafe { ReleaseStgMedium(&mut m) };
    out
}
/// An archiver unpacks into the temp folder and empties it as soon as we return: such files we do not take.
fn lasting(data: &IDataObject, files: &[String]) -> bool {
    let f = FORMATETC { cfFormat: unsafe { RegisterClipboardFormatW(w!("Shell IDList Array")) } as u16, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
    if unsafe { data.QueryGetData(&f) } == S_OK { return true; }
    let temp = std::env::temp_dir().to_string_lossy().to_lowercase();
    !files.iter().any(|f| PathBuf::from(f.to_lowercase()).starts_with(&temp))
}

impl Target {
    /// Css px of the room. PLACE is told by the dock after each change.
    fn at(&self, p: &POINTL) -> (f64, f64) { let (x, y, k) = PLACE.get(); ((p.x - x) as f64 / k, (p.y - y) as f64 / k) }
    fn over(&self, keys: MODIFIERKEYS_FLAGS, p: &POINTL) -> DROPEFFECT {
        let copy = word(self.may.get(), keys).filter(|_| self.lasting.get() && !self.files.borrow().is_empty());
        let Some(copy) = copy else { self.s.send(Msg::Gone); TAKES.set(false); return DROPEFFECT_NONE };
        let (x, y) = self.at(p);
        self.s.send(Msg::Over(x, y, self.files.borrow().clone()));
        if !TAKES.get() { DROPEFFECT_NONE } else if copy { DROPEFFECT_COPY } else { DROPEFFECT(DROPEFFECT_MOVE.0 & self.may.get().0) }
    }
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        TAKES.set(false);
        let files = data.as_ref().map(listed).unwrap_or_default();
        self.lasting.set(data.as_ref().is_some_and(|d| lasting(d, &files)));
        *self.files.borrow_mut() = if keys.contains(MK_RBUTTON) { vec![] } else { files };
        unsafe {
            self.may.set(*effect);
            *effect = self.over(keys, at);
            if let (Some(p), Some(d)) = (&self.picture, data.as_ref()) { let _ = p.DragEnter(HWND(self.h as _), d, &POINT { x: at.x, y: at.y }, *effect); }
        }
        Ok(())
    }
    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        unsafe {
            *effect = self.over(keys, at);
            if let Some(p) = &self.picture { let _ = p.DragOver(&POINT { x: at.x, y: at.y }, *effect); }
        }
        Ok(())
    }
    fn DragLeave(&self) -> windows::core::Result<()> {
        if let Some(p) = &self.picture { let _ = unsafe { p.DragLeave() }; }
        self.files.borrow_mut().clear();
        self.s.send(Msg::Gone);
        Ok(())
    }
    fn Drop(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        let copy = word(self.may.get(), keys).filter(|_| self.lasting.get() && TAKES.get());
        let files = std::mem::take(&mut *self.files.borrow_mut());
        unsafe {
            // Never "moved": whoever gave the files would delete them. We do it ourselves, afterwards.
            let sign = if copy.is_some() && !files.is_empty() { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
            if let (Some(p), Some(d)) = (&self.picture, data.as_ref()) { let _ = p.Drop(d, &POINT { x: at.x, y: at.y }, sign); }
            *effect = sign;
        }
        let (x, y) = self.at(at);
        match copy.filter(|_| !files.is_empty()) { Some(copy) => self.s.send(Msg::Dropped { x, y, files, copy }), None => self.s.send(Msg::Gone) }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn who_gives_the_files_says_what_may_happen_to_them() {
        let (all, none) = (DROPEFFECT(DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0 | 4), MODIFIERKEYS_FLAGS(1));
        assert_eq!((word(all, none), word(all, none | MK_CONTROL), word(all, none | MK_SHIFT)), (Some(false), Some(true), Some(false)));
        assert_eq!((word(all, none | MK_CONTROL | MK_SHIFT), word(all, MODIFIERKEYS_FLAGS(0x21)), word(DROPEFFECT(4), none)), (None, None, None));
        assert_eq!(word(DROPEFFECT(DROPEFFECT_COPY.0 | 4), none | MK_SHIFT), Some(true), "it keeps its file");
    }
}
