//! A field for one line of text, as an `<input>` acts: the caret, choosing with keys and mouse, the clipboard. No drawing in here.
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::System::{DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData}, Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE}};

/// `maxlength` in the page.
const MOST: usize = 400;

/// from, at: the two ends of what is chosen; the caret stands at the second one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Field { text: Vec<char>, from: usize, at: usize }

impl Field {
    pub fn text(&self) -> String { self.text.iter().collect() }
    pub fn is_empty(&self) -> bool { self.text.is_empty() }
    pub fn caret(&self) -> usize { self.at }
    pub fn chosen(&self) -> (usize, usize) { (self.from.min(self.at), self.from.max(self.at)) }
    /// The first `n` letters.
    pub fn head(&self, n: usize) -> String { self.text[..n.min(self.text.len())].iter().collect() }
    pub fn len(&self) -> usize { self.text.len() }

    pub fn put(&mut self, s: &str) {
        let (a, b) = self.chosen();
        let room = MOST.saturating_sub(self.text.len() - (b - a));
        let new: Vec<char> = s.chars().filter(|c| !c.is_control()).take(room).collect();
        self.at = a + new.len();
        self.from = self.at;
        self.text.splice(a..b, new);
    }
    /// The caret goes there; `far`: what lies between is chosen.
    pub fn go(&mut self, to: usize, far: bool) { self.at = to.min(self.text.len()); if !far { self.from = self.at; } }
    /// Where a word, or a part of a path, begins or ends beside the caret.
    fn word(&self, right: bool) -> usize {
        let part = |c: char| c.is_alphanumeric() || c == '_';
        let mut i = self.at;
        if right {
            while i < self.text.len() && part(self.text[i]) { i += 1; }
            while i < self.text.len() && !part(self.text[i]) { i += 1; }
        } else {
            while i > 0 && !part(self.text[i - 1]) { i -= 1; }
            while i > 0 && part(self.text[i - 1]) { i -= 1; }
        }
        i
    }
    /// Two presses in a row choose a word.
    pub fn word_at(&mut self, i: usize) {
        let part = |c: &char| c.is_alphanumeric() || *c == '_';
        let i = i.min(self.text.len());
        self.from = i - self.text[..i].iter().rev().take_while(|c| part(c)).count();
        self.at = i + self.text[i..].iter().take_while(|c| part(c)).count();
    }
    /// False: the key means nothing here.
    pub fn key(&mut self, vk: u16, ctrl: bool, shift: bool, clip: &mut dyn Clip) -> bool {
        let (a, b) = self.chosen();
        match (vk, ctrl) {
            (0x25, false) => self.go(if a < b && !shift { a } else { self.at.saturating_sub(1) }, shift),
            (0x27, false) => self.go(if a < b && !shift { b } else { self.at + 1 }, shift),
            (0x25, true) => self.go(self.word(false), shift),
            (0x27, true) => self.go(self.word(true), shift),
            (0x24 | 0x26, _) => self.go(0, shift),
            (0x23 | 0x28, _) => self.go(self.text.len(), shift),
            (0x08, _) => { if a == b { self.go(if ctrl { self.word(false) } else { self.at.saturating_sub(1) }, true); } self.put(""); }
            (0x2E, _) if shift && !ctrl => { if a < b { clip.write(&self.text[a..b].iter().collect::<String>()); self.put(""); } }
            (0x2E, _) => { if a == b { self.go(if ctrl { self.word(true) } else { self.at + 1 }, true); } self.put(""); }
            (0x2D, _) if shift => { let s = clip.read(); self.put(&s); }
            (0x41, true) => (self.from, self.at) = (0, self.text.len()),
            (0x43 | 0x2D, true) => if a < b { clip.write(&self.text[a..b].iter().collect::<String>()); },
            (0x58, true) => if a < b { clip.write(&self.text[a..b].iter().collect::<String>()); self.put(""); },
            (0x56, true) => { let s = clip.read(); self.put(&s); }
            _ => return false,
        }
        true
    }
}

pub trait Clip { fn read(&mut self) -> String; fn write(&mut self, s: &str); }
/// The clipboard of Windows. The window that asks for it.
pub struct Board(pub isize);
impl Board {
    fn open<T>(&self, f: impl FnOnce() -> Option<T>) -> Option<T> {
        // Another program may have it for a moment.
        for _ in 0..5 {
            if unsafe { OpenClipboard(Some(HWND(self.0 as _))) }.is_ok() { let v = f(); let _ = unsafe { CloseClipboard() }; return v; }
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        None
    }
}
const UNICODE: u32 = 13; // CF_UNICODETEXT
impl Clip for Board {
    fn read(&mut self) -> String {
        self.open(|| unsafe {
            let h = windows::Win32::Foundation::HGLOBAL(GetClipboardData(UNICODE).ok()?.0);
            let p = GlobalLock(h) as *const u16;
            if p.is_null() { return None; }
            let all = std::slice::from_raw_parts(p, (GlobalSize(h) / 2).min(MOST * 4));
            let s = String::from_utf16_lossy(&all[..all.iter().position(|c| *c == 0).unwrap_or(all.len())]);
            let _ = GlobalUnlock(h);
            Some(s)
        }).unwrap_or_default().trim_matches(['\r', '\n']).into()
    }
    fn write(&mut self, s: &str) {
        let all: Vec<u16> = s.encode_utf16().chain([0]).collect();
        self.open(|| unsafe {
            EmptyClipboard().ok()?;
            let h = GlobalAlloc(GMEM_MOVEABLE, all.len() * 2).ok()?;
            let p = GlobalLock(h) as *mut u16;
            if p.is_null() { return None; }
            std::ptr::copy_nonoverlapping(all.as_ptr(), p, all.len());
            let _ = GlobalUnlock(h);
            // From now on it belongs to Windows.
            SetClipboardData(UNICODE, Some(HANDLE(h.0))).ok()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    impl Clip for String { fn read(&mut self) -> String { self.clone() } fn write(&mut self, s: &str) { *self = s.into(); } }
    const LEFT: u16 = 0x25;
    const RIGHT: u16 = 0x27;
    const HOME: u16 = 0x24;
    const END: u16 = 0x23;
    const BACK: u16 = 8;
    const DELETE: u16 = 0x2E;

    #[test]
    fn typing_choosing_and_deleting() {
        let (mut f, mut clip) = (Field::default(), String::new());
        f.put("C:\\Prjects\\New");
        let mut press = |f: &mut Field, keys: &[(u16, bool, bool)]| for (vk, ctrl, shift) in keys { assert!(f.key(*vk, *ctrl, *shift, &mut clip)); };
        press(&mut f, &[(HOME, false, false), (RIGHT, false, false), (RIGHT, false, false), (RIGHT, false, false), (RIGHT, false, false), (RIGHT, false, false)]);
        f.put("o");
        assert_eq!((f.text().as_str(), f.caret()), ("C:\\Projects\\New", 6));
        press(&mut f, &[(END, false, false), (LEFT, true, true)]);
        assert_eq!(f.chosen(), (12, 15));
        press(&mut f, &[(0x58, true, false), (BACK, false, false), (HOME, false, true)]);
        assert_eq!((f.text().as_str(), f.chosen()), ("C:\\Projects", (0, 11)));
        press(&mut f, &[(RIGHT, false, false), (0x56, true, false), (BACK, true, false), (DELETE, false, false)]);
        assert_eq!((f.text().as_str(), clip.as_str()), ("C:\\", "New"), "the whole word before the caret");
        assert!(!f.key(0x70, false, false, &mut String::new()) && !f.key(0x41, false, false, &mut String::new()));
    }

    #[test]
    fn it_takes_so_much_and_no_line_breaks() {
        let mut f = Field::default();
        f.put(&"a".repeat(500));
        assert_eq!(f.len(), MOST);
        f.key(0x41, true, false, &mut String::new());
        f.put("one\r\ntwo\t");
        assert_eq!((f.text().as_str(), f.head(3).as_str()), ("onetwo", "one"));
        f.go(99, false);
        assert_eq!((f.caret(), f.is_empty()), (6, false));
        f.key(LEFT, false, true, &mut String::new());
        f.key(LEFT, false, false, &mut String::new());
        assert_eq!(f.chosen(), (5, 5), "to the left end of what was chosen");
        let mut g = Field::default();
        g.put("C:\\my folder");
        g.word_at(4);
        assert_eq!(g.chosen(), (3, 5));
    }
}
